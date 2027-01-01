use std::process::{Command, Stdio};

use anyhow::Context;

pub(super) trait HotkeyCommands: Send + Sync {
    fn output(&self, program: &str, args: &[&str]) -> anyhow::Result<String>;
    fn output_with_stdin(
        &self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
    ) -> anyhow::Result<String>;
    fn is_live(&self) -> bool;

    #[cfg(test)]
    fn recorded_calls(&self) -> Vec<Vec<String>> {
        Vec::new()
    }
}

pub(super) struct LiveCommands;

impl HotkeyCommands for LiveCommands {
    fn output(&self, program: &str, args: &[&str]) -> anyhow::Result<String> {
        command_output(program, args, None)
    }

    fn output_with_stdin(
        &self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
    ) -> anyhow::Result<String> {
        command_output(program, args, Some(stdin))
    }

    fn is_live(&self) -> bool {
        true
    }
}

fn command_output(
    program: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> anyhow::Result<String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("failed to spawn {program}"))?;
    if let Some(bytes) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        use std::io::Write;
        stdin
            .write_all(bytes)
            .with_context(|| format!("failed to write stdin for {program}"))?;
    }
    let output = child
        .wait_with_output()
        .with_context(|| format!("failed to wait for {program}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("{program} failed with {}: {stderr}", output.status);
    }
    String::from_utf8(output.stdout).context("command output was not utf-8")
}
