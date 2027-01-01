use std::path::PathBuf;

use super::StoreState;
use super::draki::spark_plugin::types::{ExecRequest, ExecResponse};

impl StoreState {
    pub(super) async fn run_command(&mut self, req: ExecRequest) -> Result<ExecResponse, String> {
        self.require_cap("exec")?;
        let policy = self.guard.exec_policy();
        let mapped = to_exec_request(req)?;
        let cancel = self.cancel.clone();
        let output = spark_cap_exec::exec_command(&policy, &mapped, &cancel)
            .await
            .map_err(|err| err.to_string())?;
        Ok(ExecResponse {
            exit_code: output.exit_code,
            stdout: output.stdout.into_bytes(),
            stderr: output.stderr.into_bytes(),
        })
    }

    pub(super) async fn spawn_command(&mut self, req: ExecRequest) -> Result<(), String> {
        self.require_cap("exec")?;
        let policy = self.guard.exec_policy();
        let mapped = to_exec_request(req)?;
        let cancel = self.cancel.clone();
        spark_cap_exec::spawn_detached(&policy, &mapped, &cancel)
            .await
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
}

fn to_exec_request(req: ExecRequest) -> Result<spark_cap_exec::ExecRequest, String> {
    if req.stdin.as_ref().is_some_and(|body| !body.is_empty()) || !req.env.is_empty() {
        return Err("env and stdin are not permitted".to_string());
    }
    let mut mapped = spark_cap_exec::ExecRequest::new(req.program);
    mapped.args = req.args;
    mapped.cwd = req.cwd.filter(|cwd| !cwd.is_empty()).map(PathBuf::from);
    mapped.timeout_ms = req.timeout_ms;
    Ok(mapped)
}
