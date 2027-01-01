//! Shared fixtures for process-manager guest tests.

use std::cell::RefCell;

use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, FsStat, HostApi, QueryInput};

use super::model::ProcessRow;

pub(super) const PS_SAMPLE: &str = "\
  501     1 alice  42.3   1.2 389120 01:24:10 S    /Applications/Visual Studio Code.app/Contents/MacOS/Electron --type=renderer
   80     1 root       1.0   0.2 102400 20818-14:46:02 Ss   /usr/libexec/logd
  900     1 alice   0.0   0.0   2048 00:00:02 Z    (chrome)
";

pub(super) const TASKLIST: &str = "\
\"Image Name\",\"PID\",\"Session Name\",\"Session#\",\"Mem Usage\"
\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"
\"chrome.exe\",\"4321\",\"Console\",\"1\",\"123,456 K\"
\"quote \"\"x\"\".exe\",\"77\",\"Console\",\"1\",\"2 M\"
not,a,row
";

pub(super) fn vscode_command() -> &'static str {
    "/Applications/Visual Studio Code.app/Contents/MacOS/Electron --type=renderer"
}

#[allow(clippy::too_many_arguments)]
pub(super) fn row(
    pid: u32,
    ppid: u32,
    user: &str,
    cpu: f64,
    pmem: f64,
    rss_kb: u64,
    state: &str,
    command: &str,
) -> ProcessRow {
    ProcessRow {
        pid,
        ppid,
        user: user.to_owned(),
        cpu,
        pmem,
        rss_kb,
        etime: "01:24:10".to_owned(),
        state: state.to_owned(),
        command: command.to_owned(),
    }
}

pub(super) struct Script {
    pub os: String,
    pub listing: Result<ExecResponse, String>,
    pub signals: RefCell<Vec<ExecResponse>>,
    pub calls: RefCell<Vec<(String, Vec<String>)>>,
    pub canceled: bool,
    pub existing: Vec<String>,
}

impl HostApi for Script {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(context(&self.os))
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.calls
            .borrow_mut()
            .push((req.program.clone(), req.args.clone()));
        match req.program.as_str() {
            "ps" | "tasklist" => self.listing.clone(),
            "kill" | "taskkill" => self
                .signals
                .borrow_mut()
                .pop()
                .ok_or_else(|| "no signal scripted".to_owned()),
            "sysctl" | "vm_stat" | "uptime" | "cat" | "powershell" => Ok(ExecResponse {
                exit_code: 1,
                stdout: Vec::new(),
                stderr: b"unavailable".to_vec(),
            }),
            other => Err(format!("unexpected program {other}")),
        }
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        Ok(stat(self.existing.iter().any(|item| item == path)))
    }
}

fn context(os: &str) -> ActiveContext {
    ActiveContext {
        os: os.to_owned(),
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
    }
}

fn stat(exists: bool) -> FsStat {
    FsStat {
        exists,
        is_dir: false,
        is_file: exists,
        size: 0,
        modified_ms: 0,
    }
}

pub(super) fn ok_stdout(text: &str) -> ExecResponse {
    ExecResponse {
        exit_code: 0,
        stdout: text.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

pub(super) fn input(trigger: Option<&str>, terms: &str, raw: &str, limit: u32) -> QueryInput {
    QueryInput {
        raw_query: raw.to_owned(),
        trigger: trigger.map(str::to_owned),
        terms: terms.to_owned(),
        limit,
    }
}

pub(super) fn macos_host(listing: &str) -> Script {
    Script {
        os: "macos".to_owned(),
        listing: Ok(ok_stdout(listing)),
        signals: RefCell::new(Vec::new()),
        calls: RefCell::new(Vec::new()),
        canceled: false,
        existing: Vec::new(),
    }
}
