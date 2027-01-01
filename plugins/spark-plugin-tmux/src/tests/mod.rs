mod clients;
mod panes;
mod process;
mod resolve;

use std::cell::RefCell;
use std::collections::HashMap;

use spark_plugin_guest::{ExecRequest, ExecResponse, FrontmostApp, HostApi};

/// Answers exec calls by `program args...`; anything unscripted fails like a missing command.
#[derive(Default)]
pub(crate) struct MockHost {
    pub responses: HashMap<String, Result<ExecResponse, String>>,
    pub calls: RefCell<Vec<ExecRequest>>,
    pub canceled: bool,
}

impl MockHost {
    pub fn with(mut self, command: &str, stdout: &str) -> Self {
        self.responses.insert(
            command.to_owned(),
            Ok(ExecResponse {
                exit_code: 0,
                stdout: stdout.as_bytes().to_vec(),
                stderr: Vec::new(),
            }),
        );
        self
    }

    pub fn failing(mut self, command: &str, code: i32, stderr: &str) -> Self {
        self.responses.insert(
            command.to_owned(),
            Ok(ExecResponse {
                exit_code: code,
                stdout: Vec::new(),
                stderr: stderr.as_bytes().to_vec(),
            }),
        );
        self
    }

    pub fn commands(&self) -> Vec<String> {
        self.calls.borrow().iter().map(command_line).collect()
    }
}

impl HostApi for MockHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.calls.borrow_mut().push(req.clone());
        assert!(req.env.is_empty() && req.stdin.is_none() && req.cwd.is_none());
        assert!(req.timeout_ms.is_some(), "every exec is bounded");
        self.responses
            .get(&command_line(req))
            .cloned()
            .unwrap_or_else(|| Err(format!("command not found: {}", req.program)))
    }
}

fn command_line(req: &ExecRequest) -> String {
    let mut parts = vec![req.program.clone()];
    parts.extend(req.args.iter().cloned());
    parts.join(" ")
}

pub(crate) fn ghostty(pid: u32) -> FrontmostApp {
    FrontmostApp {
        pid: Some(pid),
        bundle_id: Some("com.mitchellh.ghostty".to_owned()),
        name: Some("Ghostty".to_owned()),
    }
}

pub(crate) const PS_TREE: &str = "ps -A -o pid=,ppid=,comm=";

pub(crate) fn list_clients_cmd(socket: &[&str]) -> String {
    let mut parts: Vec<&str> = vec!["tmux"];
    parts.extend_from_slice(socket);
    parts.extend(["list-clients", "-F", crate::clients::CLIENT_FORMAT]);
    parts.join(" ")
}
