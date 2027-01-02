use spark_plugin_guest::{
    ActionKind, ActionOutcome, ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput,
};

use super::items::truncate_chars;
use super::rows::{
    format_memory_kb, parse_ps_output, parse_tasklist_output, pid_is_protected_for_os,
    process_basename, process_subtitle, signal_args,
};
use super::{execute_with, query_with, validate_exec};

const SAMPLE: &str = "\
     1   0.0   0.1   4096 /sbin/launchd
  1234  12.4   3.1 250880 /Applications/Foo.app/Contents/MacOS/Foo --port 3000
    50   1.0   0.2   1024 sshd
    99  80.0   0.1   2048 other bin
";

const TASKLIST: &str = "\
\"Image Name\",\"PID\",\"Session Name\",\"Session#\",\"Mem Usage\"
\"System\",\"4\",\"Services\",\"0\",\"148 K\"
\"low.exe\",\"12\",\"Console\",\"1\",\"512 B\"
\"chrome.exe\",\"40\",\"Console\",\"1\",\"20,480 K\"
\"same.exe\",\"30\",\"Console\",\"1\",\"20,480 K\"
\"notepad.exe\",\"10\",\"Console\",\"1\",\"100 MB\"
\"quoted,name.exe\",\"15\",\"Console\",\"1\",\"1,024 K\"
";

struct Mock {
    os: String,
    canceled: bool,
    context_error: Option<String>,
    response: Result<ExecResponse, String>,
    calls: std::cell::RefCell<Vec<ExecRequest>>,
}

impl Mock {
    fn new(os: &str, code: i32, stdout: &str, stderr: &str) -> Self {
        Self {
            os: os.to_owned(),
            canceled: false,
            context_error: None,
            response: Ok(ExecResponse {
                exit_code: code,
                stdout: stdout.as_bytes().to_vec(),
                stderr: stderr.as_bytes().to_vec(),
            }),
            calls: std::cell::RefCell::new(Vec::new()),
        }
    }

    fn failed(os: &str, err: &str) -> Self {
        Self {
            os: os.to_owned(),
            canceled: false,
            context_error: None,
            response: Err(err.to_owned()),
            calls: std::cell::RefCell::new(Vec::new()),
        }
    }
}

impl HostApi for Mock {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        if let Some(err) = &self.context_error {
            return Err(err.clone());
        }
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
        self.response.clone()
    }
}

fn query_input(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: format!("kill {terms}"),
        trigger: Some("kill".to_owned()),
        terms: terms.to_owned(),
        limit: 20,
    }
}

fn assert_exec(req: &ExecRequest, program: &str, args: &[&str]) {
    assert_eq!(req.program, program);
    assert_eq!(req.args.len(), args.len());
    for (actual, expected) in req.args.iter().zip(args.iter()) {
        assert_eq!(actual.as_str(), *expected);
    }
    assert!(req.cwd.is_none());
    assert!(req.env.is_empty());
    assert!(req.stdin.is_none());
    assert_eq!(req.timeout_ms, Some(5_000));
    assert_ne!(req.program, "sh");
    assert_ne!(req.program, "cmd");
    assert!(!req.args.iter().any(|arg| arg == "-c"));
}

fn assert_outcome(outcome: &ActionOutcome, toast: &str) {
    assert!(!outcome.close_launcher);
    assert!(outcome.refresh_results);
    assert_eq!(outcome.toast.as_deref(), Some(toast));
    assert!(outcome.copy_text.is_none());
    assert!(outcome.open_url.is_none());
    assert!(outcome.replace_query.is_none());
}

#[test]
fn parses_ranks_and_filters_ps_rows_by_name_pid_and_cmdline() {
    let rows = parse_ps_output(SAMPLE);
    assert_eq!(
        rows.iter().map(|row| row.pid).collect::<Vec<_>>(),
        [99, 1234, 50, 1]
    );
    assert_eq!(process_basename(&rows[1].command), "Foo");
    assert_eq!(process_basename(&rows[0].command), "other bin");
    assert_eq!(
        process_basename(r#"C:\Program Files\Nodejs\node.exe server.js"#),
        "node.exe"
    );
    assert_eq!(
        process_basename("python3 scripts/worker.py --port 8080"),
        "python3"
    );
    assert_eq!(process_subtitle(&rows[1]), "PID 1234 · 245 MB · 12.4% CPU");
    assert_eq!(format_memory_kb(512), "512 KB");
    assert_eq!(format_memory_kb(2 * 1024 * 1024), "2.0 GB");

    // Protected PID 1 (`launchd`) is omitted from interactive kill items, and scores descend.
    let host = Mock::new("darwin", 0, SAMPLE, "");
    let ranked = query_with(&host, query_input("")).expect("list");
    assert_eq!(
        ranked
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        ["99", "1234", "50"]
    );
    assert!(ranked[0].score > ranked[1].score && ranked[1].score > ranked[2].score);
    assert_exec(
        &host.calls.borrow()[0],
        "ps",
        &["-axo", "pid=,pcpu=,pmem=,rss=,command="],
    );

    // Search by app name, command-line flag (`3000`), and exact PID (`50`).
    let filtered = query_with(&host, query_input("foo 3000")).expect("filter");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].title, "Foo");
    assert_eq!(filtered[0].badge.as_deref(), Some("245 MB · 12.4% CPU"));
    assert_eq!(filtered[0].primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(filtered[0].primary_action.id, "term");
    assert_eq!(filtered[0].primary_action.label, "Terminate (SIGTERM)");
    assert_eq!(filtered[0].primary_action.target, "1234");
    assert_eq!(filtered[0].secondary_actions[0].id, "kill");
    assert_eq!(filtered[0].secondary_actions[0].target, "1234");
    assert_eq!(
        filtered[0].secondary_actions[0].label,
        "Force Kill (SIGKILL)"
    );

    let by_pid = query_with(&host, query_input("50")).expect("by pid");
    assert_eq!(by_pid[0].id, "50");
    assert_eq!(by_pid[0].title, "sshd");

    assert!(
        query_with(&host, query_input("zzzz-nope"))
            .expect("miss")
            .is_empty()
    );
}

#[test]
fn parses_tasklist_protects_windows_system_pid_and_formats_badges() {
    let rows = parse_tasklist_output(TASKLIST);
    assert_eq!(
        rows.iter().map(|row| row.pid).collect::<Vec<_>>(),
        [10, 30, 40, 15, 4, 12]
    );
    assert_eq!(rows[0].rss_kb, 100 * 1024);
    assert_eq!(rows[3].command, "quoted,name.exe");
    let host = Mock::new("win32", 0, TASKLIST, "");
    let items = query_with(&host, query_input("")).expect("windows");
    assert_eq!(items[0].id, "10");
    assert_eq!(items[0].badge.as_deref(), Some("100 MB"));
    assert!(items.iter().all(|item| item.id != "4"));
    assert_exec(&host.calls.borrow()[0], "tasklist", &["/FO", "CSV", "/NH"]);

    let linux = Mock::new("Linux", 0, SAMPLE, "");
    let listed = query_with(&linux, query_input("sshd")).expect("linux");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "50");
    assert_eq!(linux.calls.borrow()[0].program, "ps");
}

#[test]
fn listing_failure_and_cjk_truncation_never_panic() {
    let failed = Mock::new("macos", 1, "", "权限不足🚀无法读取系统进程列表\n");
    let items = query_with(&failed, query_input("")).expect("guide");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "error");
    assert_eq!(items[0].title, "Unable to list processes");
    assert!(items[0].subtitle.contains("权限不足"));
    assert_eq!(items[0].primary_action.kind, ActionKind::CopyText);

    let missing = Mock::failed("linux", "ps not found");
    let guide = query_with(&missing, query_input("x")).expect("spawn");
    assert!(guide[0].subtitle.contains("ps not found"));

    let mut blind = Mock::new("macos", 0, SAMPLE, "");
    blind.context_error = Some("no context".to_owned());
    let context = query_with(&blind, query_input("")).expect("context");
    assert!(context[0].subtitle.contains("no context"));
    assert!(blind.calls.borrow().is_empty());

    let mut canceled = Mock::new("macos", 0, SAMPLE, "");
    canceled.canceled = true;
    assert!(
        query_with(&canceled, query_input("foo"))
            .expect("cancel")
            .is_empty()
    );

    let raw_cjk = "后台渲染进程🚀命令行截断安全测试";
    assert_eq!(truncate_chars(raw_cjk, 0), "");
    assert_eq!(truncate_chars(raw_cjk, 8), "后台渲染进程🚀…");
    assert_eq!(truncate_chars(raw_cjk, raw_cjk.chars().count()), raw_cjk);
    for cap in 0..=18 {
        let out = truncate_chars(raw_cjk, cap);
        assert!(out.chars().count() <= cap);
    }
}

#[test]
fn signal_argv_pid_safety_exec_validator_and_outcome_flags() {
    assert_eq!(signal_args("macos", 1234, true).1, ["-KILL", "1234"]);
    assert_eq!(signal_args("linux", 1234, false).1, ["-TERM", "1234"]);
    assert_eq!(signal_args("windows", 1234, false).1, ["/PID", "1234"]);
    assert_eq!(signal_args("windows", 1234, true).1, ["/F", "/PID", "1234"]);

    assert!(validate_exec("-kill", &[]).is_err());
    assert!(validate_exec("/bin/kill", &[]).is_err());
    assert!(validate_exec("sh", &[]).is_err());
    assert!(validate_exec("kill", &["-TERM".to_owned(), "12\0".to_owned()]).is_err());
    assert!(pid_is_protected_for_os("windows", 4));

    let host = Mock::new("linux", 0, "", "");
    for forbidden in ["0", "1"] {
        let err = execute_with(&host, "term", forbidden).expect_err("system pid");
        assert!(err.contains("refusing to signal pid"), "{err}");
    }
    let win_host = Mock::new("windows", 0, "", "");
    let win_sys = execute_with(&win_host, "kill", "4").expect_err("windows system pid 4");
    assert!(win_sys.contains("refusing to signal pid 4"), "{win_sys}");

    #[cfg(not(any(target_os = "wasi", target_arch = "wasm32")))]
    {
        let self_pid = std::process::id().to_string();
        let err = execute_with(&host, "term", &self_pid).expect_err("self");
        assert!(err.contains("refusing to signal pid"), "{err}");
    }
    for invalid in ["", "-5", "--help", "abc", "999999999999", "1.5", "+12"] {
        let err = execute_with(&host, "term", invalid).expect_err("pid");
        assert!(err.contains("invalid pid"), "{invalid}: {err}");
    }
    let unknown = execute_with(&host, "pause", "1234").expect_err("action");
    assert!(unknown.contains("unsupported kill action"), "{unknown}");
    assert!(host.calls.borrow().is_empty());

    let mut canceled = Mock::new("linux", 0, "", "");
    canceled.canceled = true;
    assert_eq!(
        execute_with(&canceled, "term", "1234").expect_err("cancel"),
        "cancelled"
    );

    let mut blind = Mock::new("macos", 0, "", "");
    blind.context_error = Some("no context".to_owned());
    let err = execute_with(&blind, "term", "1234").expect_err("context");
    assert!(err.contains("no context"), "{err}");
    assert!(blind.calls.borrow().is_empty());

    let term = Mock::new("macos", 0, "", "");
    let outcome = execute_with(&term, "term", "  88 ").expect("term");
    assert_outcome(&outcome, "Sent SIGTERM to 88");
    assert_exec(&term.calls.borrow()[0], "kill", &["-TERM", "88"]);

    let kill = Mock::new("windows", 0, "", "");
    let outcome = execute_with(&kill, "kill", "4321").expect("kill");
    assert_outcome(&outcome, "Sent SIGKILL to 4321");
    assert_exec(&kill.calls.borrow()[0], "taskkill", &["/F", "/PID", "4321"]);

    let denied = Mock::new("linux", 1, "", "Operation not permitted\n");
    let err = execute_with(&denied, "kill", "222").expect_err("status");
    assert!(err.contains("kill exited with an error"), "{err}");
    assert!(err.contains("Operation not permitted"), "{err}");
    let quiet = Mock::new("linux", 9, "", "   ");
    assert_eq!(
        execute_with(&quiet, "term", "222").expect_err("empty"),
        "kill exited with an error"
    );
}
