use super::support::*;
use crate::{execute_with, query_with};

#[test]
fn alias_safety_and_glob_include() {
    assert!(is_valid_alias("web-1.internal"));
    assert!(!is_valid_alias("-bad"));
    assert!(!is_valid_alias("host name"));
    assert!(component_matches("*.conf", "a.conf"));
    assert!(!component_matches("*.conf", ".hidden.conf"));
    assert!(glob_match("a?c", "abc"));

    let hosts = parse(&[
        (
            "/var/spark/.ssh/config",
            "\
Host *\n\
    User ubuntu\n\
Include conf.d/*.conf\n\
Host -bad \"host name\" web-1.internal\n\
    HostName 10.4.4.4\n\
",
        ),
        (
            "/var/spark/.ssh/conf.d/a.conf",
            "Host from-glob\n    HostName 10.5.5.5\n",
        ),
        (
            "/var/spark/.ssh/conf.d/.hidden.conf",
            "Host hidden\n    HostName 10.6.6.6\n",
        ),
        (
            "/var/spark/.ssh/conf.d/notes.txt",
            "Host txt\n    HostName 10.7.7.7\n",
        ),
    ]);
    let mut aliases: Vec<&str> = hosts.iter().map(|item| item.alias.as_str()).collect();
    aliases.sort_unstable();
    assert_eq!(
        aliases,
        ["-bad", "from-glob", "host name", "web-1.internal"]
    );
    assert_eq!(host(&hosts, "from-glob").user, "ubuntu");
    assert_eq!(host(&hosts, "web-1.internal").hostname, "10.4.4.4");
    let items = items_from_hosts(&hosts, "");
    let titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["from-glob", "web-1.internal"]);
}

#[test]
fn connect_argv_and_applescript_keep_alias_escaped() {
    let mac = connect_command("web-1.internal", "macos", "");
    assert_eq!(mac.program, "osascript");
    assert!(mac.args[1].contains("ssh web-1.internal"));
    assert_eq!(
        mac.args
            .iter()
            .filter(|arg| arg.contains("web-1.internal"))
            .count(),
        1
    );
    assert!(!mac.args.iter().any(|arg| arg.contains("sh -c")));

    let ghost = connect_command("web-1.internal", "macos", "Ghostty");
    assert_eq!(ghost.program, "open");
    assert!(ghost.args.iter().any(|arg| arg == "web-1.internal"));
    assert_eq!(
        ghost
            .args
            .iter()
            .filter(|arg| *arg == "web-1.internal")
            .count(),
        1
    );

    let linux = connect_command("web-1.internal", "linux", "gnome-terminal");
    assert_eq!(linux.program, "gnome-terminal");
    assert_eq!(linux.args, ["--", "ssh", "--", "web-1.internal"]);

    let quoted = applescript_string("ssh web-1.internal");
    assert_eq!(quoted, "ssh web-1.internal");
    assert_eq!(applescript_string("a\"b\\c"), "a\\\"b\\\\c");
}

#[test]
fn query_returns_guide_copy_actions_and_connect() {
    let empty = MemFs::new(&[]);
    let guide = query_with(
        &empty,
        QueryInput {
            raw_query: "ssh".to_owned(),
            trigger: Some("ssh".to_owned()),
            terms: String::new(),
            limit: 0,
        },
    )
    .expect("guide");
    assert_eq!(guide.len(), 1);
    assert_eq!(guide[0].title, MISSING_HOSTS_TITLE);

    // Unrelated trigger returns empty immediately without loading SSH hosts.
    let other = query_with(
        &empty,
        QueryInput {
            raw_query: "port 22".to_owned(),
            trigger: Some("port".to_owned()),
            terms: "22".to_owned(),
            limit: 10,
        },
    )
    .expect("other");
    assert!(other.is_empty());

    let fs = MemFs::new(&[(
        "/var/spark/.ssh/config",
        "\
Host *\n\
    User ubuntu\n\
Host web-1.internal\n\
    HostName 10.1.1.1\n\
    Port 2222\n\
    ProxyJump bastion\n\
",
    )]);
    let items = query_with(
        &fs,
        QueryInput {
            raw_query: "ssh web".to_owned(),
            trigger: Some("ssh".to_owned()),
            terms: "web".to_owned(),
            limit: 0,
        },
    )
    .expect("items");
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item.title, "web-1.internal");
    assert_eq!(item.subtitle, "ubuntu@10.1.1.1:2222 via bastion");
    assert_eq!(item.primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(item.primary_action.id, "connect");
    assert_eq!(item.primary_action.target, "web-1.internal");
    assert_eq!(item.secondary_actions[0].label, "Copy ssh Command");
    assert_eq!(item.secondary_actions[0].target, "ssh web-1.internal");
    assert_eq!(item.secondary_actions[0].kind, ActionKind::CopyText);
    assert_eq!(item.secondary_actions[1].label, "Copy HostName");
    assert_eq!(item.secondary_actions[1].target, "10.1.1.1");
    assert_eq!(item.secondary_actions[2].label, "Copy scp Template");
    assert_eq!(
        item.secondary_actions[2].target,
        "scp ./file web-1.internal:~/"
    );

    let err = execute_with(&fs, "connect", "-bad").expect_err("reject");
    assert!(err.contains("invalid"));
    let outcome = execute_with(&fs, "connect", "web-1.internal").expect("connect");
    assert!(outcome.close_launcher);
    assert!(!outcome.refresh_results);
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Connecting to web-1.internal…")
    );
    assert!(matches_global_query("  SSH  "));
    assert!(matches_global_query("连接服务器"));
    assert!(!matches_global_query("ssh prod"));
}

#[test]
fn supports_gnome_kgx_ptyxis_and_windows_wt_powershell() {
    for (hint, expected) in [
        ("kgx", "kgx"),
        ("GNOME Console", "kgx"),
        ("控制台 org.gnome.Console", "kgx"),
        ("ptyxis", "ptyxis"),
        ("Ptyxis", "ptyxis"),
        ("gnome-terminal", "gnome-terminal"),
    ] {
        let cmd = connect_command("web-1.internal", "linux", hint);
        assert_eq!(cmd.program, expected, "hint={hint}");
        assert_eq!(cmd.args, ["--", "ssh", "--", "web-1.internal"]);
    }

    let mac_iterm_bundle = connect_command("web-1.internal", "macos", "终端 com.googlecode.iterm2");
    assert_eq!(mac_iterm_bundle.program, "osascript");
    assert!(mac_iterm_bundle.args[1].contains("iTerm"));

    let xterm = connect_command("web-1.internal", "linux", "xterm");
    assert_eq!(xterm.program, "xterm");
    assert_eq!(xterm.args, ["-e", "ssh", "--", "web-1.internal"]);

    let nautilus = connect_command("web-1.internal", "linux", "org.gnome.Nautilus");
    assert_eq!(nautilus.program, "xterm");

    for wt_hint in ["wt.exe", "WindowsTerminal", "Windows Terminal"] {
        let wt = connect_command("web-1.internal", "windows", wt_hint);
        assert_eq!(wt.program, "wt", "hint={wt_hint}");
        assert_eq!(
            wt.args,
            ["-w", "0", "new-tab", "--", "ssh", "--", "web-1.internal"]
        );
    }

    let ps = connect_command("web-1.internal", "windows", "powershell.exe");
    assert_eq!(ps.program, "powershell");
    assert_eq!(ps.args, ["-NoExit", "-Command", "& 'ssh' 'web-1.internal'"]);

    let cmd_fallback = connect_command("web-1.internal", "windows", "");
    assert_eq!(cmd_fallback.program, "cmd");
    assert_eq!(
        cmd_fallback.args,
        ["/C", "start", "", "ssh", "--", "web-1.internal"]
    );

    use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};
    use std::cell::RefCell;

    struct WinSshHost {
        found: &'static str,
        probes: RefCell<Vec<(String, Vec<String>)>>,
        spawned: RefCell<Vec<(String, Vec<String>)>>,
    }
    impl HostApi for WinSshHost {
        fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
            self.probes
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
        fn spawn_detached(&self, req: &ExecRequest) -> Result<(), String> {
            self.spawned
                .borrow_mut()
                .push((req.program.clone(), req.args.clone()));
            Ok(())
        }
    }

    let win_host = WinSshHost {
        found: "powershell",
        probes: RefCell::new(Vec::new()),
        spawned: RefCell::new(Vec::new()),
    };
    crate::launch::connect(&win_host, "web-1.internal", "windows", "").unwrap();
    let probes = win_host.probes.borrow();
    assert_eq!(probes.len(), 3);
    assert_eq!(probes[0].0, "cmd");
    assert_eq!(probes[0].1, ["/C", "where", "wt"]);
    assert_eq!(probes[1].1, ["/C", "where", "pwsh"]);
    assert_eq!(probes[2].1, ["/C", "where", "powershell"]);
    assert_eq!(win_host.spawned.borrow()[0].0, "powershell");
}

#[test]
fn execute_with_probes_and_uses_bundle_id_when_app_name_is_localized() {
    use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, HostApi};
    use std::cell::RefCell;

    struct FrontmostHost {
        os: &'static str,
        frontmost_app: Option<&'static str>,
        frontmost_bundle_id: Option<&'static str>,
        installed: &'static [&'static str],
        probes: RefCell<Vec<(String, Vec<String>)>>,
        spawned: RefCell<Vec<(String, Vec<String>)>>,
    }

    impl HostApi for FrontmostHost {
        fn get_context(&self) -> Result<ActiveContext, String> {
            Ok(ActiveContext {
                os: self.os.to_owned(),
                active_dir: None,
                selected_files: Vec::new(),
                frontmost_app: self.frontmost_app.map(str::to_owned),
                frontmost_bundle_id: self.frontmost_bundle_id.map(str::to_owned),
                frontmost_pid: None,
                browser_app: None,
                browser_url: None,
                browser_title: None,
                config_dir: "/cfg".to_owned(),
                cache_dir: "/cache".to_owned(),
                home_dir: Some(HOME.to_owned()),
                desktop_dir: None,
            })
        }

        fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
            self.probes
                .borrow_mut()
                .push((req.program.clone(), req.args.clone()));
            let ok = if self.os == "windows" {
                req.program == "cmd"
                    && req.args.len() == 3
                    && req.args[0] == "/C"
                    && req.args[1] == "where"
                    && self.installed.contains(&req.args[2].as_str())
            } else {
                req.args == ["--version"] && self.installed.contains(&req.program.as_str())
            };
            Ok(ExecResponse {
                exit_code: if ok { 0 } else { 1 },
                stdout: Vec::new(),
                stderr: Vec::new(),
            })
        }

        fn spawn_detached(&self, req: &ExecRequest) -> Result<(), String> {
            self.spawned
                .borrow_mut()
                .push((req.program.clone(), req.args.clone()));
            Ok(())
        }
    }

    // Localized GNOME Console ("控制台") with desktop ID `org.gnome.Console` selects `kgx` directly!
    let localized_gnome = FrontmostHost {
        os: "linux",
        frontmost_app: Some("控制台"),
        frontmost_bundle_id: Some("org.gnome.Console"),
        installed: &["ptyxis", "kgx"],
        probes: RefCell::new(Vec::new()),
        spawned: RefCell::new(Vec::new()),
    };
    execute_with(&localized_gnome, "connect", "web-1.internal").unwrap();
    assert_eq!(localized_gnome.spawned.borrow()[0].0, "kgx");

    for non_term in [Some("Firefox"), Some("Code")] {
        let linux_host = FrontmostHost {
            os: "linux",
            frontmost_app: non_term,
            frontmost_bundle_id: None,
            installed: &["kgx"],
            probes: RefCell::new(Vec::new()),
            spawned: RefCell::new(Vec::new()),
        };
        execute_with(&linux_host, "connect", "web-1.internal").unwrap();
        let spawned = linux_host.spawned.borrow();
        assert_eq!(spawned[0].0, "kgx", "frontmost={non_term:?}");
        assert_eq!(spawned[0].1, ["--", "ssh", "--", "web-1.internal"]);
    }

    let win_term = FrontmostHost {
        os: "windows",
        frontmost_app: Some("WindowsTerminal"),
        frontmost_bundle_id: None,
        installed: &["wt", "powershell"],
        probes: RefCell::new(Vec::new()),
        spawned: RefCell::new(Vec::new()),
    };
    execute_with(&win_term, "connect", "web-1.internal").unwrap();
    assert_eq!(win_term.probes.borrow().len(), 1);
    assert_eq!(win_term.probes.borrow()[0].1, ["/C", "where", "wt"]);
    assert_eq!(win_term.spawned.borrow()[0].0, "wt");

    let win_cmd_fallback = FrontmostHost {
        os: "windows",
        frontmost_app: Some("Firefox"),
        frontmost_bundle_id: None,
        installed: &[],
        probes: RefCell::new(Vec::new()),
        spawned: RefCell::new(Vec::new()),
    };
    execute_with(&win_cmd_fallback, "connect", "web-1.internal").unwrap();
    assert_eq!(win_cmd_fallback.spawned.borrow()[0].0, "cmd");
}
