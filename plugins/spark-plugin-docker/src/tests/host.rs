use super::support::{CONTAINERS, IMAGES, ScriptedHost, args, input};
use crate::{execute_with, query_with};

#[test]
fn mock_host_lists_running_first_and_falls_back_to_podman() {
    let mut host = ScriptedHost::docker();
    host.listing = Ok((0, CONTAINERS, ""));
    let items = query_with(&host, input(Some("dk"), "", "dk")).unwrap();
    assert_eq!(items[0].title, "web");
    let calls = host.calls.borrow();
    assert_eq!(calls[0].program, "docker");
    assert_eq!(calls[0].args, args(&["version"]));
    assert_eq!(calls[1].args[0], "ps");
    assert_eq!(calls[1].timeout_ms, Some(8_000));
    assert!(calls[1].cwd.is_none());
    assert!(calls[1].env.is_empty());
    assert!(calls[1].stdin.is_none());
    drop(calls);

    let mut podman = ScriptedHost::docker();
    podman.version_ok = &["podman"];
    podman.listing = Ok((0, IMAGES, ""));
    let images = query_with(&podman, input(Some("dk"), "img", "dk img")).unwrap();
    assert!(images.iter().any(|item| item.title == "alpine:3.19"));
    assert_eq!(podman.calls.borrow()[0].program, "docker");
    assert_eq!(podman.calls.borrow()[1].program, "podman");
    assert_eq!(podman.calls.borrow().last().unwrap().args[0], "images");
}

#[test]
fn mock_host_daemon_error_is_a_guide_and_unsafe_execute_is_rejected() {
    let mut host = ScriptedHost::docker();
    host.listing = Ok((1, "", "Cannot connect to the Docker daemon"));
    let items = query_with(&host, input(Some("dk"), "", "dk")).unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].title.contains("not running"));
    assert!(items[0].id.contains("guide"));

    let missing = ScriptedHost {
        version_ok: &[],
        ..ScriptedHost::docker()
    };
    let guide = query_with(&missing, input(None, "", "docker")).unwrap();
    assert!(guide[0].title.contains("not found"));

    let err = execute_with(&host, "exec", "redis;rm -rf /").unwrap_err();
    assert!(err.contains("invalid"), "{err}");
    let unknown = execute_with(&host, "pause", "redis").unwrap_err();
    assert!(unknown.contains("unsupported"), "{unknown}");
    host.canceled = true;
    assert!(
        execute_with(&host, "stop", "redis")
            .unwrap_err()
            .contains("cancelled")
    );
    assert!(
        query_with(&host, input(Some("dk"), "", "dk"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn mock_host_start_stop_rm_argv_and_terminal_spawn() {
    let host = ScriptedHost::docker();
    let started = execute_with(&host, "start", "batch").unwrap();
    assert!(!started.close_launcher);
    assert!(started.refresh_results);
    assert_eq!(started.toast.as_deref(), Some("Started container batch"));
    let calls = host.calls.borrow();
    let start = calls
        .iter()
        .find(|call| call.args.first().is_some_and(|arg| arg == "start"))
        .unwrap();
    assert_eq!(start.program, "docker");
    assert_eq!(start.args, args(&["start", "batch"]));
    drop(calls);

    let stopped = execute_with(&host, "stop", "web").unwrap();
    assert!(!stopped.close_launcher);
    assert!(stopped.refresh_results);
    let removed = execute_with(&host, "rm", "batch").unwrap();
    assert!(removed.refresh_results);
    let calls = host.calls.borrow();
    assert!(calls.iter().any(|call| call.args == args(&["stop", "web"])));
    assert!(calls.iter().any(|call| call.args == args(&["rm", "batch"])));
    drop(calls);

    let shell = execute_with(&host, "exec", "web").unwrap();
    assert!(shell.close_launcher);
    assert!(!shell.refresh_results);
    let spawned = host.spawn.borrow();
    assert_eq!(spawned.len(), 1);
    assert_eq!(spawned[0].program, "osascript");
    assert!(spawned[0].args[1].contains("'docker' 'exec' '-it' 'web' 'sh'"));
    assert!(!spawned[0].args.iter().any(|arg| arg.contains("sh -c")));
    drop(spawned);

    let mut linux = ScriptedHost::docker();
    linux.os = "linux".to_owned();
    linux.available = &["gnome-terminal"];
    let logs = execute_with(&linux, "logs", "web").unwrap();
    assert!(logs.close_launcher);
    let spawned = linux.spawn.borrow();
    assert_eq!(spawned[0].program, "gnome-terminal");
    assert_eq!(spawned[0].args[0], "--");
    assert_eq!(
        spawned[0].args[1..],
        args(&["docker", "logs", "-f", "web"])[..]
    );

    let mut windows = ScriptedHost::docker();
    windows.os = "windows".to_owned();
    windows.available = &["wt"];
    let run = execute_with(&windows, "run-image", "alpine:3.19").unwrap();
    assert!(run.close_launcher);
    let spawned = windows.spawn.borrow();
    assert_eq!(spawned[0].program, "wt");
    assert_eq!(
        spawned[0].args,
        args(&[
            "-w",
            "0",
            "new-tab",
            "--",
            "docker",
            "run",
            "--rm",
            "-it",
            "alpine:3.19",
            "sh",
        ])
    );
    assert!(
        spawned[0]
            .args
            .windows(2)
            .any(|pair| pair == ["--rm", "-it"])
    );
}

#[test]
fn mutation_failure_returns_stderr_without_panic() {
    let mut host = ScriptedHost::docker();
    host.mutation_ok = false;
    host.mutation_stderr = "container is not running";
    let err = execute_with(&host, "stop", "web").unwrap_err();
    assert!(err.contains("container is not running"), "{err}");
}

#[test]
fn launches_gnome_kgx_ptyxis_and_windows_powershell() {
    use crate::terminal::{
        WindowsTerminal, linux_terminal_command, windows_launch_command, windows_terminal_command,
    };

    let wt_guarded =
        windows_terminal_command(true, &args(&["docker", "logs", "-f", "a;split-pane"]));
    assert_eq!(wt_guarded.program, "wt");
    assert_eq!(
        wt_guarded.args,
        args(&[
            "-w",
            "0",
            "new-tab",
            "--",
            "docker",
            "logs",
            "-f",
            "a;split-pane"
        ])
    );

    let cli = args(&["docker", "exec", "-it", "web", "sh"]);
    for term in ["kgx", "ptyxis", "gnome-terminal"] {
        let cmd = linux_terminal_command(term, &cli);
        assert_eq!(cmd.program, term);
        assert_eq!(cmd.args[0], "--");
        assert_eq!(cmd.args[1..], cli[..]);
    }
    let ps = windows_launch_command(WindowsTerminal::PowerShell, &cli).unwrap();
    assert_eq!(ps.program, "powershell");
    assert_eq!(ps.args[0], "-NoExit");
    assert_eq!(ps.args[1], "-Command");
    assert_eq!(ps.args[2], "& 'docker' 'exec' '-it' 'web' 'sh'");

    let mut kgx_host = ScriptedHost::docker();
    kgx_host.os = "linux".to_owned();
    kgx_host.available = &["kgx"];
    execute_with(&kgx_host, "logs", "web").unwrap();
    assert_eq!(kgx_host.spawn.borrow()[0].program, "kgx");
    assert_eq!(kgx_host.spawn.borrow()[0].args[0], "--");

    let mut ps_host = ScriptedHost::docker();
    ps_host.os = "windows".to_owned();
    ps_host.available = &["powershell"];
    execute_with(&ps_host, "logs", "web").unwrap();
    assert_eq!(ps_host.spawn.borrow()[0].program, "powershell");
    let win_calls = ps_host.calls.borrow();
    assert!(
        win_calls
            .iter()
            .any(|c| c.program == "cmd" && c.args == args(&["/C", "where", "wt"]))
    );
    assert!(
        win_calls
            .iter()
            .any(|c| c.program == "cmd" && c.args == args(&["/C", "where", "powershell"]))
    );
    assert!(!win_calls.iter().any(
        |c| matches!(c.program.as_str(), "wt" | "pwsh" | "powershell")
            && c.args == args(&["--version"])
    ));

    let mut cmd_host = ScriptedHost::docker();
    cmd_host.os = "windows".to_owned();
    cmd_host.available = &[];
    execute_with(&cmd_host, "logs", "web").unwrap();
    assert_eq!(cmd_host.spawn.borrow()[0].program, "cmd");
    assert_eq!(
        cmd_host.spawn.borrow()[0].args[..3],
        args(&["/C", "start", ""])
    );
}
