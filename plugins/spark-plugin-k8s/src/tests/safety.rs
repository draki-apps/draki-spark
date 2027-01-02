use super::host::MockHost;
use super::{owned, run_execute, sample_kubeconfig};
use crate::actions::{build_exec_args, get_json_args};
use crate::parse::require_forward_target;

#[test]
fn exec_spawn_uses_only_allowlisted_terminal_program() {
    let mut host = MockHost::with_config(sample_kubeconfig());
    host.os = "linux".to_owned();
    run_execute(&host, "exec", r#"{"pod":"nginx"}"#).unwrap();
    let spawned = host.spawned.lock().expect("spawned").clone();
    assert_eq!(spawned[0].program, "xterm");
    assert_eq!(
        spawned[0].args,
        owned(&["-e", "kubectl", "exec", "-it", "nginx", "--", "sh"])
    );
    assert_eq!(build_exec_args("nginx").unwrap()[0], "kubectl");
}

#[test]
fn forward_target_rejects_extra_slash_and_unknown_kind() {
    assert!(require_forward_target("svc/api").is_ok());
    assert!(require_forward_target("pod/nginx").is_ok());
    assert!(require_forward_target("deploy/api").is_err());
    assert!(require_forward_target("svc/a/b").is_err());
    assert!(require_forward_target("svc/").is_err());
    assert!(require_forward_target("-svc/api").is_err());
}

#[test]
fn unsafe_namespace_is_not_passed_as_flag() {
    let args = get_json_args("pods", Some("bad;ns"));
    assert!(args.iter().all(|arg| !arg.contains(';')));
    assert!(!args.iter().any(|arg| arg == "-n"));
    let safe = get_json_args("pods", Some("payments"));
    assert_eq!(
        safe,
        owned(&["get", "pods", "-n", "payments", "-o", "json"])
    );
}

#[test]
fn canceled_execute_does_not_spawn() {
    let mut host = MockHost::with_config(sample_kubeconfig());
    host.canceled = true;
    let err = run_execute(&host, "use-context", r#"{"name":"prod"}"#).unwrap_err();
    assert_eq!(err, "canceled");
    assert!(host.commands.lock().expect("commands").is_empty());
}

#[test]
fn nonzero_kubectl_exit_is_an_error() {
    let host = MockHost::with_config(sample_kubeconfig());
    let err = run_execute(&host, "use-context", r#"{"name":"prod"}"#).unwrap_err();
    assert!(err.contains("kubectl exited"), "{err}");
}

#[test]
fn port_zero_is_rejected() {
    let host = MockHost::with_config(sample_kubeconfig());
    let err = run_execute(
        &host,
        "port-forward",
        r#"{"target":"pod/nginx","local":0,"remote":80}"#,
    )
    .unwrap_err();
    assert!(err.contains("invalid"), "{err}");
    assert!(host.spawned.lock().expect("spawned").is_empty());
}

#[test]
fn gnome_and_windows_terminal_builders_support_kgx_ptyxis_wt_and_powershell() {
    use crate::actions::terminal::{HostOs, terminal_shell_command};

    let argv = owned(&["kubectl", "logs", "-f", "nginx"]);
    for term in ["kgx", "ptyxis", "gnome-terminal"] {
        let cmd = terminal_shell_command(HostOs::Linux, Some(term), false, false, &argv);
        assert_eq!(cmd.program, term);
        assert_eq!(cmd.args, owned(&["--", "kubectl", "logs", "-f", "nginx"]));
    }
    let wt = terminal_shell_command(HostOs::Windows, Some("wt.exe"), false, false, &argv);
    assert_eq!(wt.program, "wt");
    assert_eq!(
        wt.args,
        owned(&["-w", "0", "new-tab", "--", "kubectl", "logs", "-f", "nginx"])
    );
    let ps = terminal_shell_command(HostOs::Windows, Some("powershell.exe"), false, false, &argv);
    assert_eq!(ps.program, "powershell");
    assert_eq!(ps.args[0], "-NoExit");
    assert_eq!(ps.args[1], "-Command");
    assert_eq!(ps.args[2], "& 'kubectl' 'logs' '-f' 'nginx'");
}

#[test]
fn windows_terminal_probe_uses_cmd_where_instead_of_version_flag() {
    use crate::actions::terminal::terminal_launch_for_host;
    use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};
    use std::cell::RefCell;

    struct WinProbeHost {
        found: &'static str,
        calls: RefCell<Vec<(String, Vec<String>)>>,
    }
    impl HostApi for WinProbeHost {
        fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
            self.calls
                .borrow_mut()
                .push((req.program.clone(), req.args.clone()));
            let ok = req.program == "cmd"
                && req.args.len() == 3
                && req.args[0] == "/C"
                && req.args[1] == "where"
                && req.args[2] == self.found;
            Ok(ExecResponse {
                exit_code: if ok { 0 } else { 1 },
                stdout: Vec::new(),
                stderr: Vec::new(),
            })
        }
    }

    let argv = owned(&["kubectl", "logs", "-f", "nginx"]);
    let host = WinProbeHost {
        found: "powershell",
        calls: RefCell::new(Vec::new()),
    };
    let cmd = terminal_launch_for_host(&host, "windows", None, &argv);
    assert_eq!(cmd.program, "powershell");
    let calls = host.calls.borrow();
    assert_eq!(
        *calls,
        vec![
            ("cmd".to_owned(), owned(&["/C", "where", "wt"])),
            ("cmd".to_owned(), owned(&["/C", "where", "pwsh"])),
            ("cmd".to_owned(), owned(&["/C", "where", "powershell"])),
        ]
    );
}

#[test]
fn linux_terminal_probe_verifies_hint_binary_and_falls_back_cleanly() {
    use crate::actions::terminal::terminal_launch_for_host;
    use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};
    use std::cell::RefCell;

    struct LinuxProbeHost {
        installed: &'static [&'static str],
        calls: RefCell<Vec<String>>,
    }
    impl HostApi for LinuxProbeHost {
        fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
            self.calls.borrow_mut().push(req.program.clone());
            let ok = req.args == ["--version"] && self.installed.contains(&req.program.as_str());
            Ok(ExecResponse {
                exit_code: if ok { 0 } else { 1 },
                stdout: Vec::new(),
                stderr: Vec::new(),
            })
        }
    }

    let argv = owned(&["kubectl", "logs", "-f", "nginx"]);

    // Non-terminal app with "Console" in its name must not blindly pick uninstalled `kgx`.
    let ptyxis_host = LinuxProbeHost {
        installed: &["ptyxis"],
        calls: RefCell::new(Vec::new()),
    };
    let cmd = terminal_launch_for_host(&ptyxis_host, "linux", Some("DevConsole"), &argv);
    assert_eq!(cmd.program, "ptyxis");
    assert_eq!(cmd.args, owned(&["--", "kubectl", "logs", "-f", "nginx"]));
    assert_eq!(*ptyxis_host.calls.borrow(), vec!["kgx", "ptyxis"]);

    // When no GNOME terminal is installed at all, `has_gnome_terminal` is false -> falls back to `xterm`.
    let bare_host = LinuxProbeHost {
        installed: &[],
        calls: RefCell::new(Vec::new()),
    };
    let fallback = terminal_launch_for_host(&bare_host, "linux", Some("DevConsole"), &argv);
    assert_eq!(fallback.program, "xterm");
    assert_eq!(
        fallback.args,
        owned(&["-e", "kubectl", "logs", "-f", "nginx"])
    );

    // When `gnome-terminal` is installed, probing selects it with `--`.
    let gnome_host = LinuxProbeHost {
        installed: &["gnome-terminal"],
        calls: RefCell::new(Vec::new()),
    };
    let gnome = terminal_launch_for_host(&gnome_host, "linux", Some("Firefox"), &argv);
    assert_eq!(gnome.program, "gnome-terminal");
    assert_eq!(gnome.args, owned(&["--", "kubectl", "logs", "-f", "nginx"]));
}
