use std::path::Path;

use spark_plugin_guest::{
    ActionKind, ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput,
};

use super::items::{match_item, parse_vimgrep};
use super::parse::{parse_grep_args, rg_command_args};
use super::query_with;

struct MockHost {
    canceled: bool,
    active_dir: Option<String>,
    home_dir: Option<String>,
    response: Result<ExecResponse, String>,
    calls: std::cell::RefCell<Vec<ExecRequest>>,
}

impl HostApi for MockHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(context(self.active_dir.clone(), self.home_dir.clone()))
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.calls.borrow_mut().push(req.clone());
        self.response.clone()
    }
}

pub(super) fn context(active_dir: Option<String>, home_dir: Option<String>) -> ActiveContext {
    ActiveContext {
        os: "macos".to_owned(),
        active_dir,
        selected_files: Vec::new(),
        frontmost_app: None,
        frontmost_bundle_id: None,
        frontmost_pid: None,
        browser_app: None,
        browser_url: None,
        browser_title: None,
        config_dir: "/tmp/config".to_owned(),
        cache_dir: "/tmp/cache".to_owned(),
        home_dir,
        desktop_dir: None,
    }
}

fn input(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: format!("rg {terms}"),
        trigger: Some("rg".to_owned()),
        terms: terms.to_owned(),
        limit: 20,
    }
}

#[test]
fn parses_quotes_and_safe_flags_without_a_shell() {
    let query = parse_grep_args(r#"-i -t rs "foo bar" baz"#).unwrap();
    assert_eq!(query.pattern, "foo bar baz");
    assert_eq!(query.args, vec!["--ignore-case", "--type", "rs"]);

    let query = parse_grep_args(r#"--type=rust -g '*.rs' -F needle"#).unwrap();
    assert_eq!(query.pattern, "needle");
    assert_eq!(
        query.args,
        vec!["--type", "rust", "--glob", "*.rs", "--fixed-strings"]
    );

    let query = parse_grep_args(r#"-itrs -w -- --pre"#).unwrap();
    assert_eq!(query.pattern, "--pre");
    assert_eq!(
        query.args,
        vec!["--ignore-case", "--type", "rs", "--word-regexp"]
    );

    let injected = parse_grep_args(r#"'$(touch pwned); rm -rf /'"#).unwrap();
    let argv = rg_command_args(&injected, "/tmp/project");
    assert_eq!(argv[argv.len() - 2], injected.pattern);
    assert_eq!(argv.last().map(String::as_str), Some("/tmp/project"));
    assert!(
        !argv
            .iter()
            .any(|arg| arg == "sh" || arg == "-c" || arg == "--pre")
    );
}

#[test]
fn rejects_dangerous_and_unknown_flags() {
    for sample in [
        "--pre cat",
        "--pre=cat",
        "--hostname-bin id",
        "--pre-glob *.txt",
        "--glob-file globs",
        "--config cfg",
        "--files",
        "-f names.txt",
    ] {
        let err = parse_grep_args(sample).unwrap_err();
        assert_eq!(err.title, "Flag not allowed", "{sample}");
        assert!(err.subtitle.contains("blocked"), "{sample}");
    }
    assert_eq!(
        parse_grep_args("--json needle").unwrap_err().title,
        "Unsupported flag"
    );
    assert!(
        parse_grep_args("\"unterminated")
            .unwrap_err()
            .subtitle
            .contains("Unclosed quote")
    );
    assert_eq!(
        parse_grep_args("-i").unwrap_err().title,
        "Enter a search pattern"
    );
    assert_eq!(
        parse_grep_args("-t").unwrap_err().title,
        "Missing flag value"
    );
    assert_eq!(
        parse_grep_args("-t -bad").unwrap_err().title,
        "Invalid flag value"
    );
}

#[test]
fn parses_vimgrep_paths_with_colons_and_builds_actions() {
    let parsed = parse_vimgrep("/tmp/my file.rs:4:2:hello world").unwrap();
    assert_eq!(parsed.line, 4);
    assert_eq!(parsed.column, 2);
    let item = match_item(&parsed, Path::new("/tmp"), 0);
    assert_eq!(item.id, "live-grep:/tmp/my file.rs:4:2");
    assert_eq!(item.title, "my file.rs:4:2");
    assert_eq!(item.badge.as_deref(), Some(":4:2"));
    assert_eq!(item.path.as_deref(), Some("/tmp/my file.rs"));
    assert_eq!(item.primary_action.kind, ActionKind::OpenPath);
    assert_eq!(item.secondary_actions[0].id, "open-at-line");
    assert_eq!(item.secondary_actions[0].label, "Open at Line in Editor");
    assert_eq!(item.secondary_actions[0].kind, ActionKind::PluginExecute);
    assert_eq!(item.secondary_actions[0].target, "/tmp/my file.rs:4:2");
    assert_eq!(item.secondary_actions[1].kind, ActionKind::CopyPath);
    assert_eq!(item.secondary_actions[1].id, "copy-path");
    assert_eq!(item.secondary_actions[2].kind, ActionKind::CopyText);
    assert_eq!(item.secondary_actions[2].target, "/tmp/my file.rs:4:2");
    assert_eq!(item.secondary_actions[3].kind, ActionKind::RevealInFinder);
}

#[test]
fn query_uses_active_dir_and_does_not_spawn_for_blocked_flags() {
    let host = MockHost {
        canceled: false,
        active_dir: Some("/work/app".to_owned()),
        home_dir: Some("/acct/dev".to_owned()),
        response: Ok(ExecResponse {
            exit_code: 0,
            stdout: b"/work/app/src/main.rs:3:1:fn spark() {}\n".to_vec(),
            stderr: Vec::new(),
        }),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    let blocked = query_with(&host, input("--pre id")).unwrap();
    assert_eq!(blocked[0].title, "Flag not allowed");
    assert!(host.calls.borrow().is_empty());

    let items = query_with(&host, input("-t rust spark")).unwrap();
    assert_eq!(items[0].title, "main.rs:3:1");
    assert_eq!(items[0].primary_action.kind, ActionKind::OpenPath);
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .any(|action| action.id == "open-at-line")
    );
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .any(|action| action.kind == ActionKind::CopyPath)
    );
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .any(|action| action.kind == ActionKind::RevealInFinder)
    );
    let call = host.calls.borrow()[0].clone();
    assert_eq!(call.program, "rg");
    assert_eq!(call.cwd.as_deref(), Some("/work/app"));
    assert!(
        call.args
            .windows(2)
            .any(|pair| pair == ["--vimgrep", "--no-heading"])
    );
    assert_eq!(call.args[call.args.len() - 2], "spark");
    assert_eq!(call.args.last().map(String::as_str), Some("/work/app"));
    assert!(!call.args.iter().any(|arg| arg == "sh" || arg == "-c"));
}

#[test]
fn missing_directory_empty_pattern_and_cancel() {
    let host = MockHost {
        canceled: false,
        active_dir: None,
        home_dir: Some("/acct/dev".to_owned()),
        response: Err("not found".to_owned()),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    assert_eq!(
        query_with(&host, input("")).unwrap()[0].id,
        "live-grep:hint:usage"
    );
    assert_eq!(
        query_with(&host, input("needle")).unwrap()[0].title,
        "No active directory"
    );
    let host = MockHost {
        canceled: true,
        active_dir: Some("/work".to_owned()),
        home_dir: Some("/acct/dev".to_owned()),
        response: Err("not found".to_owned()),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    assert!(query_with(&host, input("needle")).unwrap().is_empty());
}

#[test]
fn exec_errors_and_no_matches() {
    let host = MockHost {
        canceled: false,
        active_dir: Some("/work".to_owned()),
        home_dir: Some("/acct/dev".to_owned()),
        response: Err("rg: no such file or directory".to_owned()),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    assert_eq!(
        query_with(&host, input("needle")).unwrap()[0].title,
        "ripgrep (rg) is not installed"
    );

    let host = MockHost {
        canceled: false,
        active_dir: Some("/work".to_owned()),
        home_dir: Some("/acct/dev".to_owned()),
        response: Ok(ExecResponse {
            exit_code: 1,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    assert_eq!(
        query_with(&host, input("needle")).unwrap()[0].title,
        "No matches"
    );

    let host = MockHost {
        canceled: false,
        active_dir: Some("/work".to_owned()),
        home_dir: Some("/acct/dev".to_owned()),
        response: Ok(ExecResponse {
            exit_code: 2,
            stdout: Vec::new(),
            stderr: b"bad regex\n".to_vec(),
        }),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    assert_eq!(
        query_with(&host, input("needle")).unwrap()[0].subtitle,
        "bad regex"
    );
}

#[test]
fn accepts_hidden_flags_and_leading_path_override() {
    let query = parse_grep_args("--no-ignore --hidden needle").unwrap();
    assert_eq!(query.pattern, "needle");
    assert_eq!(query.path_override, None);
    assert_eq!(query.args, vec!["--no-ignore", "--hidden"]);

    let query = parse_grep_args("~/src fn main").unwrap();
    assert_eq!(query.path_override.as_deref(), Some("~/src"));
    assert_eq!(query.pattern, "fn main");
    assert!(query.args.is_empty());

    let query = parse_grep_args("/tmp/repo --ignore-case --no-ignore needle").unwrap();
    assert_eq!(query.path_override.as_deref(), Some("/tmp/repo"));
    assert_eq!(query.pattern, "needle");
    assert_eq!(query.args, vec!["--ignore-case", "--no-ignore"]);

    let dotted = parse_grep_args("/tmp/../etc needle").unwrap();
    assert_eq!(dotted.path_override.as_deref(), Some("/tmp/../etc"));
    assert_eq!(dotted.pattern, "needle");

    let only_path = parse_grep_args("~/src").unwrap_err();
    assert_eq!(only_path.title, "Enter a search pattern");
    assert_eq!(
        only_path.subtitle,
        "Searching inside ~/src — type text after a space"
    );

    assert_eq!(
        parse_grep_args("--no-ignore=1 needle").unwrap_err().title,
        "Unsupported flag"
    );
    assert_eq!(
        parse_grep_args("--hidden=yes needle").unwrap_err().title,
        "Unsupported flag"
    );
    assert!(
        parse_grep_args("--json needle")
            .unwrap_err()
            .subtitle
            .contains("--no-ignore, or --hidden")
    );
}

#[test]
fn query_expands_tilde_and_names_the_search_root() {
    let host = MockHost {
        canceled: false,
        active_dir: Some("/work".to_owned()),
        home_dir: Some("/acct/dev".to_owned()),
        response: Ok(ExecResponse {
            exit_code: 1,
            stdout: Vec::new(),
            stderr: Vec::new(),
        }),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    let empty = query_with(&host, input("~/src --hidden fn main")).unwrap();
    assert_eq!(empty[0].title, "No matches");
    assert_eq!(empty[0].subtitle, "Nothing in /acct/dev/src matched");
    let call = host.calls.borrow()[0].clone();
    assert_eq!(call.program, "rg");
    assert_eq!(call.cwd.as_deref(), Some("/acct/dev/src"));
    assert!(call.args.iter().any(|arg| arg == "--hidden"));
    let split = call.args.iter().position(|arg| arg == "--").unwrap();
    assert_eq!(call.args[split + 1], "fn main");
    assert_eq!(call.args[split + 2], "/acct/dev/src");
    assert!(!call.args[..split].iter().any(|arg| arg == "/acct/dev/src"));

    let host = MockHost {
        canceled: false,
        active_dir: None,
        home_dir: Some("/acct/dev".to_owned()),
        response: Ok(ExecResponse {
            exit_code: 0,
            stdout: b"/tmp/demo/lib.rs:2:1:needle here\n".to_vec(),
            stderr: Vec::new(),
        }),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    let items = query_with(&host, input("/tmp/demo --no-ignore needle")).unwrap();
    assert_eq!(items[0].title, "lib.rs:2:1");
    let call = host.calls.borrow()[0].clone();
    assert_eq!(call.cwd.as_deref(), Some("/tmp/demo"));
    assert!(call.args.iter().any(|arg| arg == "--no-ignore"));
    assert_eq!(call.args[call.args.len() - 2], "needle");
    assert_eq!(call.args.last().map(String::as_str), Some("/tmp/demo"));
}

#[test]
fn tilde_without_home_does_not_spawn() {
    let host = MockHost {
        canceled: false,
        active_dir: Some("/work".to_owned()),
        home_dir: None,
        response: Err("should not run".to_owned()),
        calls: std::cell::RefCell::new(Vec::new()),
    };
    let items = query_with(&host, input("~ needle")).unwrap();
    assert_eq!(items[0].title, "No home directory");
    assert!(host.calls.borrow().is_empty());
}

#[test]
fn parses_windows_drive_path_override_and_vimgrep_rows() {
    let query = parse_grep_args("C:/Accounts/dev/work --ignore-case AlphaNeedle").unwrap();
    assert_eq!(query.path_override.as_deref(), Some("C:/Accounts/dev/work"));
    assert_eq!(query.pattern, "AlphaNeedle");

    let parsed = parse_vimgrep(r"C:\Accounts\dev\work\src\lib.rs:1:2:AlphaNeedle").unwrap();
    let item = match_item(&parsed, Path::new("C:/Accounts/dev/work"), 0);
    assert_eq!(item.title, "lib.rs:1:2");
    assert_eq!(
        item.path.as_deref(),
        Some(r"C:\Accounts\dev\work\src\lib.rs")
    );
    assert!(item.subtitle.starts_with("src/lib.rs:1:2 · "));
}
