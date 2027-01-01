use spark_plugin_guest::{
    ActionKind, ActionOutcome, ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput,
};

use super::rows::{
    parse_ps_output, parse_tasklist_output, process_basename, process_subtitle, signal_args,
};
use super::{execute_with, query_with};

const SAMPLE: &str = "\
  1234  12.4   3.1 250880 /Applications/Foo.app/Contents/MacOS/Foo
    50   1.0   0.2   1024 sshd
    99  80.0   0.1   2048 other bin
";

const TASKLIST: &str = "\
\"Image Name\",\"PID\",\"Session Name\",\"Session#\",\"Mem Usage\"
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
fn parses_ranks_and_filters_ps_rows() {
    let rows = parse_ps_output(SAMPLE);
    assert_eq!(
        rows.iter().map(|row| row.pid).collect::<Vec<_>>(),
        [99, 1234, 50]
    );
    assert_eq!(process_basename(&rows[1].command), "Foo");
    assert_eq!(process_basename(&rows[0].command), "other bin");
    assert_eq!(process_subtitle(&rows[1]), "PID 1234 · 245 MB · 12.4% CPU");
    let tied = parse_ps_output(
        "    7   5.0   1.0   100 low\n    8   5.0   1.0   900 high-b\n    3   5.0   1.0   900 high-a\n",
    );
    assert_eq!(
        tied.iter().map(|row| row.pid).collect::<Vec<_>>(),
        [3, 8, 7]
    );
    let bad_cpu = parse_ps_output("  2 bad 1 9999 slow\n  1 10.0 1 10 fast\n");
    assert_eq!(bad_cpu[0].pid, 1);

    let host = Mock::new("macos", 0, SAMPLE, "");
    let ranked = query_with(&host, query_input("")).expect("list");
    assert_eq!(
        ranked
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        ["99", "1234", "50"]
    );
    assert_eq!(ranked[0].score, 1);
    assert_exec(
        &host.calls.borrow()[0],
        "ps",
        &["-axo", "pid=,pcpu=,pmem=,rss=,comm="],
    );
    let filtered = query_with(&host, query_input("foo")).expect("filter");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].title, "Foo");
    assert_eq!(filtered[0].badge.as_deref(), Some("SIGTERM"));
    assert_eq!(filtered[0].primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(filtered[0].primary_action.id, "term");
    assert_eq!(filtered[0].primary_action.target, "1234");
    assert_eq!(filtered[0].secondary_actions[0].id, "kill");
    assert_eq!(filtered[0].secondary_actions[0].target, "1234");
    assert_eq!(
        filtered[0].secondary_actions[0].label,
        "Force Kill (SIGKILL)"
    );
    assert!(
        query_with(&host, query_input("zzzz-nope"))
            .expect("miss")
            .is_empty()
    );
}

#[test]
fn parses_tasklist_and_lists_from_context_os() {
    let rows = parse_tasklist_output(TASKLIST);
    assert_eq!(
        rows.iter().map(|row| row.pid).collect::<Vec<_>>(),
        [10, 30, 40, 15, 12]
    );
    assert_eq!(rows[0].rss_kb, 100 * 1024);
    assert_eq!(rows[3].command, "quoted,name.exe");
    let host = Mock::new("Windows", 0, TASKLIST, "");
    let items = query_with(&host, query_input("")).expect("windows");
    assert_eq!(items[0].id, "10");
    assert_exec(&host.calls.borrow()[0], "tasklist", &["/FO", "CSV", "/NH"]);
    let linux = Mock::new("Linux", 0, SAMPLE, "");
    let listed = query_with(&linux, query_input("sshd")).expect("linux");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, "50");
    assert_eq!(linux.calls.borrow()[0].program, "ps");
}

#[test]
fn listing_failure_returns_a_guide_item() {
    let failed = Mock::new("macos", 1, "", "permission denied\n");
    let items = query_with(&failed, query_input("")).expect("guide");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "error");
    assert_eq!(items[0].title, "Unable to list processes");
    assert!(items[0].subtitle.contains("permission denied"));
    assert_eq!(items[0].primary_action.kind, ActionKind::CopyText);
    assert_eq!(items[0].primary_action.target, "Unable to list processes");
    assert_eq!(items[0].score, 1);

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
    assert!(canceled.calls.borrow().is_empty());
}

#[test]
fn signal_argv_pid_safety_and_outcome_flags() {
    assert_eq!(signal_args("macos", 1234, true).1, ["-KILL", "1234"]);
    assert_eq!(signal_args("linux", 1234, false).1, ["-TERM", "1234"]);
    assert_eq!(signal_args("windows", 1234, false).1, ["/PID", "1234"]);
    assert_eq!(signal_args("windows", 1234, true).1, ["/F", "/PID", "1234"]);

    let host = Mock::new("linux", 0, "", "");
    for forbidden in ["0", "1"] {
        let err = execute_with(&host, "term", forbidden).expect_err("system pid");
        assert!(err.contains("refusing to signal pid"), "{err}");
    }
    #[cfg(not(any(target_os = "wasi", target_arch = "wasm32")))]
    {
        let self_pid = std::process::id().to_string();
        let err = execute_with(&host, "term", &self_pid).expect_err("self");
        assert!(err.contains("refusing to signal pid"), "{err}");
    }
    for invalid in ["", "-5", "abc", "999999999999", "1.5", "+12"] {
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
