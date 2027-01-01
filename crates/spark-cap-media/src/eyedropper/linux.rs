//! Linux color pickers. Each candidate is argv-only and killed on timeout or drop.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;

use super::parse::parse_picker_output;

pub(super) const PICKER_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_PICKER_OUTPUT_BYTES: usize = 64 * 1024;

#[derive(Debug)]
enum PickerAttempt {
    Missing,
    Cancelled,
    Picked(String),
    Failed(std::io::Error),
}

pub(super) async fn sample_screen_color() -> anyhow::Result<Option<String>> {
    const CANDIDATES: &[(&str, &[&str])] = &[
        ("hyprpicker", &["-n", "-f", "hex"]),
        ("xcolor", &[]),
        ("zenity", &["--color-selection"]),
    ];
    for (program, args) in CANDIDATES {
        match run_external_picker(program, args, PICKER_TIMEOUT).await {
            PickerAttempt::Missing => continue,
            PickerAttempt::Cancelled => return Ok(None),
            PickerAttempt::Picked(hex) => return Ok(Some(hex)),
            PickerAttempt::Failed(error) => {
                anyhow::bail!("failed to launch `{program}`: {error}");
            }
        }
    }
    anyhow::bail!(
        "No screen color picker found. Install `hyprpicker`, `xcolor`, or `zenity`, then try Pick Color from Screen again."
    )
}

async fn run_external_picker(program: &str, args: &[&str], timeout: Duration) -> PickerAttempt {
    let mut child = match tokio::process::Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return PickerAttempt::Missing;
        }
        Err(error) => return PickerAttempt::Failed(error),
    };
    let mut stdout_pipe = child.stdout.take();
    let mut buf = Vec::new();
    let wait_and_read = async {
        if let Some(pipe) = stdout_pipe.as_mut() {
            pipe.take(MAX_PICKER_OUTPUT_BYTES as u64)
                .read_to_end(&mut buf)
                .await?;
        }
        child.wait().await
    };
    match tokio::time::timeout(timeout, wait_and_read).await {
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            PickerAttempt::Failed(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("`{program}` timed out after {}s", timeout.as_secs()),
            ))
        }
        Ok(Err(error)) => {
            let _ = child.kill().await;
            PickerAttempt::Failed(error)
        }
        Ok(Ok(_status)) => match parse_picker_output(&String::from_utf8_lossy(&buf)) {
            Some(hex) => PickerAttempt::Picked(hex),
            None => PickerAttempt::Cancelled,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn external_picker_kills_hung_subprocess_on_timeout() {
        assert_eq!(PICKER_TIMEOUT, Duration::from_secs(60));
        #[cfg(unix)]
        {
            let attempt =
                run_external_picker("/bin/sleep", &["5"], Duration::from_millis(60)).await;
            assert!(
                matches!(attempt, PickerAttempt::Failed(ref err) if err.kind() == std::io::ErrorKind::TimedOut),
                "expected timeout, got {attempt:?}"
            );
        }
    }
}
