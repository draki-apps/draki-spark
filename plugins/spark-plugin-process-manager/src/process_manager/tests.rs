use std::cell::RefCell;

use spark_plugin_guest::ActionKind;

use super::execute_with;
use super::model::{SortMode, TopQuery};
use super::names::{app_bundle_path, process_basename, process_display_name, process_item_path};
use super::parse::{parse_ps_output, parse_tasklist_csv};
use super::query::{matches_global_query, parse_top_query};
use super::query_with;
use super::rank::select_rows;
use super::signal::{unix_plan_signal, windows_plan_signal};
use super::support::{
    PS_SAMPLE, Script, TASKLIST, input, macos_host, ok_stdout, row, vscode_command,
};

#[test]
fn parses_ps_rows_with_spaced_commands_and_app_bundles() {
    let rows = parse_ps_output(PS_SAMPLE);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].pid, 501);
    assert_eq!(rows[0].ppid, 1);
    assert_eq!(rows[0].user, "alice");
    assert!((rows[0].cpu - 42.3).abs() < 0.001);
    assert!((rows[0].pmem - 1.2).abs() < 0.001);
    assert_eq!(rows[0].rss_kb, 389_120);
    assert_eq!(rows[0].etime, "01:24:10");
    assert_eq!(rows[0].state, "S");
    assert_eq!(rows[0].command, vscode_command());
    assert_eq!(rows[1].etime, "20818-14:46:02");
    assert_eq!(rows[1].state, "Ss");
    assert_eq!(process_basename(vscode_command()), "Electron");
    assert_eq!(process_display_name(vscode_command()), "Visual Studio Code");
    assert_eq!(
        app_bundle_path(vscode_command()).as_deref(),
        Some("/Applications/Visual Studio Code.app")
    );
    assert_eq!(
        process_item_path(vscode_command()).as_deref(),
        Some("/Applications/Visual Studio Code.app")
    );
    assert_eq!(process_basename("sleep 10"), "sleep");
    let chrome = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome --type=gpu";
    assert_eq!(process_basename(chrome), "Google Chrome");
    assert_eq!(process_display_name(chrome), "Google Chrome");
}

#[test]
fn sorts_by_cpu_versus_memory_and_filters() {
    let rows = vec![
        row(10, 1, "me", 5.0, 0.1, 1_000, "S", "cmd-a"),
        row(12, 1, "me", 5.0, 0.2, 2_000, "S", "cmd-b"),
        row(11, 1, "zz-user", 5.0, 0.2, 2_000, "R", "cmd-c"),
        row(501, 1, "alice", 42.3, 1.2, 389_120, "S", vscode_command()),
        row(
            700,
            1,
            "alice",
            3.0,
            8.0,
            2_097_152,
            "R",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome --type=gpu",
        ),
    ];
    let cpu = select_rows(
        &rows,
        &TopQuery {
            sort: SortMode::Cpu,
            filter: String::new(),
        },
    );
    assert_eq!(
        cpu.iter().map(|row| row.pid).collect::<Vec<_>>(),
        vec![501, 11, 12, 10, 700]
    );
    let memory = select_rows(&rows, &parse_top_query("mem"));
    assert_eq!(memory[0].pid, 700);
    assert_eq!(memory[1].pid, 501);
    let chrome = select_rows(&rows, &parse_top_query("mem chrome"));
    assert_eq!(chrome.len(), 1);
    assert_eq!(chrome[0].pid, 700);
    let code = select_rows(&rows, &parse_top_query("code"));
    assert_eq!(code.len(), 1);
    assert_eq!(code[0].pid, 501);
}

#[test]
fn query_lists_ps_and_builds_signal_actions() {
    let host = macos_host(PS_SAMPLE);
    let items = query_with(&host, input(Some("top"), "", "top", 20)).expect("query");
    let calls = host.calls.borrow();
    assert_eq!(calls[0].0, "ps");
    assert_eq!(
        calls[0].1,
        [
            "-axo",
            "pid=,ppid=,user=,pcpu=,pmem=,rss=,etime=,state=,args="
        ]
    );
    drop(calls);
    let code = items.iter().find(|item| item.id == "501").expect("code");
    assert_eq!(code.title, "Visual Studio Code");
    assert_eq!(code.badge.as_deref(), Some("42.3% CPU"));
    assert_eq!(
        code.subtitle,
        "PID 501 · 380 MB (1.2%) · 42.3% CPU · alice · 01:24:10"
    );
    assert_eq!(code.primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(code.primary_action.id, "term");
    assert_eq!(code.primary_action.target, "501");
    assert_eq!(code.secondary_actions[0].id, "kill");
    assert_eq!(code.secondary_actions[0].label, "Force Kill (SIGKILL)");
    assert_eq!(code.secondary_actions[1].id, "stop");
    assert_eq!(code.secondary_actions[1].label, "Suspend (SIGSTOP)");
    assert_eq!(code.secondary_actions[2].kind, ActionKind::CopyText);
    assert_eq!(code.secondary_actions[2].target, "501");
    let preview = code.preview_text.as_deref().expect("preview");
    assert!(preview.contains("**Visual Studio Code**"));
    assert!(preview.contains("- **State:** Sleeping"));
    assert!(preview.contains("- **Memory:** 380 MB (1.2%)"));

    let mut with_bundle = macos_host(PS_SAMPLE);
    with_bundle
        .existing
        .push("/Applications/Visual Studio Code.app".to_owned());
    let revealed_items =
        query_with(&with_bundle, input(Some("top"), "", "top", 20)).expect("query with bundle");
    let revealed_code = revealed_items
        .iter()
        .find(|item| item.id == "501")
        .expect("code");
    assert!(
        revealed_code.secondary_actions.iter().any(|action| {
            action.id == "reveal"
                && action.kind == ActionKind::RevealInFinder
                && action.target == "/Applications/Visual Studio Code.app"
        }),
        "expected Reveal in Finder when fs_stat succeeds"
    );

    let sorted = execute_with(&with_bundle, "sort-cpu", "").expect("sort-cpu");
    assert_eq!(sorted.replace_query.as_deref(), Some("top cpu "));
    let sorted_mem = execute_with(&with_bundle, "sort-mem", "").expect("sort-mem");
    assert_eq!(sorted_mem.replace_query.as_deref(), Some("top mem "));
}

#[test]
fn protected_pid_copies_instead_of_signaling() {
    let listing = "    1     0 root    0.1   0.1     1024 00:01:00 Ss   /sbin/launchd\n";
    let host = macos_host(listing);
    let items = query_with(&host, input(Some("top"), "pid", "top pid", 20)).expect("query");
    let launchd = items.iter().find(|item| item.id == "1").expect("pid 1");
    assert_eq!(launchd.primary_action.kind, ActionKind::CopyText);
    assert_eq!(launchd.primary_action.target, "1");
    assert!(
        launchd
            .secondary_actions
            .iter()
            .all(|action| action.kind != ActionKind::PluginExecute)
    );
}

#[test]
fn signal_argv_refreshes_without_closing() {
    let host = Script {
        os: "macos".to_owned(),
        listing: Ok(ok_stdout("")),
        signals: RefCell::new(vec![ok_stdout("")]),
        calls: RefCell::new(Vec::new()),
        canceled: false,
        existing: Vec::new(),
    };
    let outcome = execute_with(&host, "term", "1234").expect("term");
    assert!(!outcome.close_launcher);
    assert!(outcome.refresh_results);
    assert_eq!(outcome.toast.as_deref(), Some("Sent SIGTERM to PID 1234"));
    let calls = host.calls.borrow();
    assert_eq!(calls[0].0, "kill");
    assert_eq!(calls[0].1, ["-TERM", "1234"]);
    assert_eq!(
        unix_plan_signal("kill", 1234).expect("kill").1,
        "Sent SIGKILL to PID 1234"
    );
    assert_eq!(
        unix_plan_signal("stop", 80).expect("stop").1,
        "Suspended PID 80 (SIGSTOP)"
    );
    assert_eq!(
        unix_plan_signal("cont", 80).expect("cont").1,
        "Resumed PID 80 (SIGCONT)"
    );
}

#[test]
fn refuses_protected_invalid_unknown_and_canceled() {
    let host = macos_host("");
    for forbidden in ["0", "1"] {
        let err = execute_with(&host, "term", forbidden).expect_err("protected");
        assert!(err.contains("refusing to signal pid"), "{err}");
    }
    for invalid in ["", "-5", "abc", "999999999999", "1.5"] {
        let err = execute_with(&host, "term", invalid).expect_err("invalid");
        assert!(err.contains("invalid pid"), "{err}");
    }
    let err = execute_with(&host, "pause", "1234").expect_err("unknown");
    assert!(err.contains("unsupported process action"), "{err}");
    let canceled = Script {
        canceled: true,
        ..macos_host("")
    };
    assert!(
        query_with(&canceled, input(Some("top"), "", "top", 20))
            .expect("query")
            .is_empty()
    );
    assert_eq!(
        execute_with(&canceled, "term", "1234").expect_err("canceled"),
        "canceled"
    );
}

#[test]
fn windows_tasklist_and_taskkill_force() {
    let rows = parse_tasklist_csv(TASKLIST);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].user, "");
    assert_eq!(rows[1].pid, 4321);
    assert_eq!(rows[1].user, "");
    assert_eq!(rows[1].rss_kb, 123_456);
    assert_eq!(rows[2].command, "quote \"x\".exe");
    assert_eq!(rows[2].rss_kb, 2 * 1024);

    let verbose_csv = "\
\"Image Name\",\"PID\",\"Session Name\",\"Session#\",\"Mem Usage\",\"Status\",\"User Name\",\"CPU Time\",\"Window Title\"
\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\",\"Unknown\",\"NT AUTHORITY\\SYSTEM\",\"0:12:00\",\"N/A\"
\"chrome.exe\",\"4321\",\"Console\",\"1\",\"123,456 K\",\"Running\",\"WORKSTATION\\alice\",\"0:01:23\",\"Spark\"
\"svchost.exe\",\"888\",\"Services\",\"0\",\"16,384 K\",\"Unknown\",\"N/A\",\"0:00:04\",\"N/A\"
";
    let verbose_rows = parse_tasklist_csv(verbose_csv);
    assert_eq!(verbose_rows.len(), 3);
    assert_eq!(verbose_rows[0].user, r"NT AUTHORITY\SYSTEM");
    assert_eq!(verbose_rows[1].pid, 4321);
    assert_eq!(verbose_rows[1].user, r"WORKSTATION\alice");
    assert_eq!(verbose_rows[1].rss_kb, 123_456);
    assert_eq!(verbose_rows[2].user, "");

    let host = Script {
        os: "windows".to_owned(),
        listing: Ok(ok_stdout(verbose_csv)),
        signals: RefCell::new(vec![ok_stdout("")]),
        calls: RefCell::new(Vec::new()),
        canceled: false,
        existing: Vec::new(),
    };
    let items = query_with(&host, input(Some("top"), "mem", "top mem", 0)).expect("query");
    let chrome = items.iter().find(|item| item.id == "4321").expect("chrome");
    assert!(chrome.subtitle.contains(r"WORKSTATION\alice"));
    assert!(!chrome.subtitle.contains("Console"));
    assert!(items.len() <= 50);
    let outcome = execute_with(&host, "kill", "4321").expect("kill");
    assert!(outcome.refresh_results);
    assert!(!outcome.close_launcher);
    assert_eq!(outcome.toast.as_deref(), Some("Force killed PID 4321"));
    let calls = host.calls.borrow();
    assert_eq!(calls[0].0, "tasklist");
    assert_eq!(calls[0].1, ["/FO", "CSV", "/NH", "/V"]);
    assert!(
        calls
            .iter()
            .any(|(prog, argv)| prog == "taskkill" && argv == &["/F", "/PID", "4321"])
    );
    assert!(
        windows_plan_signal("stop", 42)
            .expect_err("stop")
            .contains("not supported on Windows")
    );
}

#[test]
fn parses_linux_proc_and_windows_host_stats() {
    use super::model::HostOs;
    use super::parse::{parse_proc_loadavg, parse_proc_meminfo, parse_windows_host_stats};
    use super::stats::collect_host_stats;
    use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, HostApi};

    let meminfo = "\
MemTotal:       16384000 kB
MemFree:         2048000 kB
MemAvailable:    6144000 kB
Buffers:          512000 kB
Cached:          3584000 kB
";
    assert_eq!(parse_proc_meminfo(meminfo), Some(10_240_000 * 1024));
    assert_eq!(
        parse_proc_loadavg("0.42 1.15 0.88 2/815 12345\n"),
        Some([0.42, 1.15, 0.88])
    );

    let win_out = "\
TotalVisibleMemorySize=33554432
FreePhysicalMemory=16777216
LoadPercentage=18
LoadPercentage=26
";
    let (win_mem, win_cpu) = parse_windows_host_stats(win_out);
    assert_eq!(win_mem, Some(16_777_216 * 1024));
    assert_eq!(win_cpu, Some(22.0));

    struct StatsMock {
        meminfo: &'static str,
        loadavg: &'static str,
        win: &'static str,
    }
    impl HostApi for StatsMock {
        fn get_context(&self) -> Result<ActiveContext, String> {
            Err("unused".into())
        }
        fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
            let out = match (req.program.as_str(), req.args.first().map(String::as_str)) {
                ("cat", Some("/proc/meminfo")) => self.meminfo,
                ("cat", Some("/proc/loadavg")) => self.loadavg,
                ("powershell", _) => self.win,
                _ => return Err("unexpected".into()),
            };
            Ok(ok_stdout(out))
        }
    }

    let mock = StatsMock {
        meminfo,
        loadavg: "0.50 0.75 1.00 1/400 999\n",
        win: win_out,
    };
    let linux_stats = collect_host_stats(&mock, HostOs::Linux);
    assert_eq!(linux_stats.memory_bytes, Some(10_240_000 * 1024));
    assert_eq!(linux_stats.load, Some([0.50, 0.75, 1.00]));

    let win_stats = collect_host_stats(&mock, HostOs::Windows);
    assert_eq!(win_stats.memory_bytes, Some(16_777_216 * 1024));
    assert_eq!(win_stats.cpu_percent, Some(22.0));
}

#[test]
fn global_keywords_match_exactly_and_pick_memory() {
    for query in [
        "top",
        "TOP",
        "  top  ",
        "内存占用",
        "Activity   Monitor",
        "Process Manager",
    ] {
        assert!(matches_global_query(query), "{query}");
    }
    for query in ["stop", "topaz", "cpu", "内存", "my process manager"] {
        assert!(!matches_global_query(query), "{query}");
    }
    let host = macos_host(PS_SAMPLE);
    let items = query_with(&host, input(None, "", "内存占用", 20)).expect("query");
    assert_eq!(items[0].badge.as_deref(), Some("MEM"));
    assert_eq!(items[0].primary_action.target, "top cpu ");
}
