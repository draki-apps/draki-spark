use std::cell::RefCell;

use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput};

use crate::{execute_with, query_with};

struct MockHost {
    os: String,
    canceled: bool,
    scripts: RefCell<Vec<Result<ExecResponse, String>>>,
    calls: RefCell<Vec<ExecRequest>>,
}

impl HostApi for MockHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: String::new(),
            cache_dir: String::new(),
            home_dir: None,
            desktop_dir: None,
        })
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.calls.borrow_mut().push(req.clone());
        let mut scripts = self.scripts.borrow_mut();
        if scripts.is_empty() {
            return Err("no scripted response".to_owned());
        }
        scripts.remove(0)
    }
}

fn host(os: &str, scripts: Vec<Result<ExecResponse, String>>) -> MockHost {
    MockHost {
        os: os.to_owned(),
        canceled: false,
        scripts: RefCell::new(scripts),
        calls: RefCell::new(Vec::new()),
    }
}

fn ok_stdout(text: &str) -> Result<ExecResponse, String> {
    Ok(ExecResponse {
        exit_code: 0,
        stdout: text.as_bytes().to_vec(),
        stderr: Vec::new(),
    })
}

fn input(trigger: Option<&str>, terms: &str, raw: &str, limit: u32) -> QueryInput {
    QueryInput {
        raw_query: raw.to_owned(),
        trigger: trigger.map(str::to_owned),
        terms: terms.to_owned(),
        limit,
    }
}

#[test]
fn discovery_and_signals_use_argv_without_a_shell() {
    let sample = "node 1234 dev 20u IPv4 TCP 127.0.0.1:3000 (LISTEN)\n";
    let mock = host("macos", vec![ok_stdout(sample)]);
    let items = query_with(&mock, input(Some("port"), "3000", "port 3000", 20)).unwrap();
    assert_eq!(items[0].title, ":3000 · node");
    let call = mock.calls.borrow()[0].clone();
    assert_eq!(call.program, "lsof");
    assert_eq!(call.args, ["-nP", "-iTCP", "-sTCP:LISTEN", "-iUDP"]);
    assert!(call.cwd.is_none());
    assert!(call.env.is_empty());
    assert!(call.stdin.is_none());
    assert_eq!(call.timeout_ms, Some(5_000));
    assert!(!shell_program(&call.program));

    let linux = host("linux", vec![ok_stdout("")]);
    let _ = query_with(&linux, input(Some("port"), "", "port", 0)).unwrap();
    let ss = linux.calls.borrow()[0].clone();
    assert_eq!(ss.program, "ss");
    assert_eq!(ss.args, ["-tlnpH"]);

    let windows = host(
        "windows",
        vec![
            ok_stdout("TCP 0.0.0.0:80 0.0.0.0:0 LISTENING 9\n"),
            ok_stdout("\"httpd.exe\",\"9\",\"Console\",\"1\",\"1 K\"\n"),
        ],
    );
    let listed = query_with(&windows, input(Some("port"), "", "port", 10)).unwrap();
    assert_eq!(listed[0].title, ":80 · httpd");
    let calls = windows.calls.borrow().clone();
    assert_eq!(calls[0].program, "netstat");
    assert_eq!(calls[0].args, ["-ano", "-p", "TCP"]);
    assert_eq!(calls[1].program, "tasklist");
    assert_eq!(calls[1].args, ["/FO", "CSV", "/NH"]);

    let killer = host("macos", vec![ok_stdout(""), ok_stdout("")]);
    let outcome = execute_with(&killer, "term".to_owned(), " 4321 ".to_owned()).unwrap();
    assert_success(&outcome, false, 4321);
    let forced = execute_with(&killer, "kill".to_owned(), "4321".to_owned()).unwrap();
    assert_success(&forced, true, 4321);
    let signals = killer.calls.borrow().clone();
    assert_eq!(signals[0].program, "kill");
    assert_eq!(signals[0].args, ["-TERM", "4321"]);
    assert_eq!(signals[1].args, ["-KILL", "4321"]);
    assert!(signals.iter().all(|call| !shell_program(&call.program)));
    assert!(
        signals
            .iter()
            .all(|call| call.args.iter().all(|arg| arg != "-c"))
    );

    let win_kill = host("windows", vec![ok_stdout(""), ok_stdout("")]);
    execute_with(&win_kill, "term".to_owned(), "4321".to_owned()).unwrap();
    execute_with(&win_kill, "kill".to_owned(), "4321".to_owned()).unwrap();
    let win_calls = win_kill.calls.borrow().clone();
    assert_eq!(win_calls[0].program, "taskkill");
    assert_eq!(win_calls[0].args, ["/PID", "4321"]);
    assert_eq!(win_calls[1].args, ["/F", "/PID", "4321"]);
}

#[test]
fn execute_refuses_protected_invalid_and_unknown_actions() {
    let mock = host("macos", Vec::new());
    for forbidden in ["0", "1", &std::process::id().to_string()] {
        let err = execute_with(&mock, "term".to_owned(), forbidden.to_owned()).unwrap_err();
        assert!(err.contains("refusing to signal pid"), "{err}");
    }
    for invalid in ["", "-5", "abc", "999999999999", "1.5", " 12a"] {
        let err = execute_with(&mock, "kill".to_owned(), invalid.to_owned()).unwrap_err();
        assert!(err.contains("invalid pid"), "{err}");
    }
    let err = execute_with(&mock, "pause".to_owned(), "1234".to_owned()).unwrap_err();
    assert!(err.contains("unsupported port action"), "{err}");
    assert!(mock.calls.borrow().is_empty());

    let mut canceled = host("macos", Vec::new());
    canceled.canceled = true;
    let err = execute_with(&canceled, "term".to_owned(), "1234".to_owned()).unwrap_err();
    assert_eq!(err, "canceled");
    assert!(
        query_with(&canceled, input(Some("port"), "", "port", 20))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn failed_discovery_returns_a_guide_and_linux_falls_back() {
    let failed = host(
        "macos",
        vec![Ok(ExecResponse {
            exit_code: 1,
            stdout: Vec::new(),
            stderr: b"permission denied".to_vec(),
        })],
    );
    let guide = query_with(&failed, input(Some("port"), "", "port", 5)).unwrap();
    assert_eq!(guide.len(), 1);
    assert_eq!(guide[0].title, "Unable to list listening ports");
    assert!(guide[0].subtitle.contains("lsof"));

    let fallback = host(
        "linux",
        vec![
            Err("ss: no such file".to_owned()),
            ok_stdout("node 9 dev 4u IPv4 TCP *:9 (LISTEN)\n"),
        ],
    );
    let items = query_with(&fallback, input(Some("port"), "", "port", 5)).unwrap();
    assert_eq!(items[0].title, ":9 · node");
    let calls = fallback.calls.borrow().clone();
    assert_eq!(calls[0].program, "ss");
    assert_eq!(calls[1].program, "lsof");
    assert_eq!(calls[1].args, ["-nP", "-iTCP", "-sTCP:LISTEN"]);
}

#[test]
fn global_keyword_filter_and_zero_limit() {
    let sample = "\
node 77 dev 20u IPv4 TCP *:3000 (LISTEN)
other 9 dev 22u IPv4 TCP *:13000 (LISTEN)
python 88 dev 21u IPv4 TCP *:8080 (LISTEN)
";
    let mock = host("macos", vec![ok_stdout(sample), ok_stdout(sample)]);
    let ranked = query_with(&mock, input(None, "", "port 3000", 0)).unwrap();
    assert_eq!(ranked.len(), 2);
    assert_eq!(ranked[0].title, ":3000 · node");
    assert_eq!(ranked[1].title, ":13000 · other");
    assert!(ranked[0].score > ranked[1].score);
    let unrelated = query_with(&mock, input(None, "node", "node", 0)).unwrap();
    assert!(unrelated.is_empty());
    let named = query_with(&mock, input(Some("port"), "node", "port node", 0)).unwrap();
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].title, ":3000 · node");
    let other_trigger = query_with(&mock, input(Some("ssh"), "3000", "ssh 3000", 10)).unwrap();
    assert!(other_trigger.is_empty());
}

fn assert_success(outcome: &spark_plugin_guest::ActionOutcome, force: bool, pid: u32) {
    assert!(!outcome.close_launcher);
    assert!(outcome.refresh_results);
    let signal = if force { "SIGKILL" } else { "SIGTERM" };
    assert_eq!(
        outcome.toast.as_deref(),
        Some(format!("Freed port via {signal} (PID {pid})").as_str())
    );
}

fn shell_program(program: &str) -> bool {
    matches!(
        program,
        "sh" | "bash" | "zsh" | "cmd" | "powershell" | "pwsh"
    )
}
