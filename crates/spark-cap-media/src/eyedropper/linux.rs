//! Linux color pickers. Each candidate is argv-only and killed on drop.

use std::process::Stdio;

use super::parse::parse_picker_output;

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
        match run_external_picker(program, args).await {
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

async fn run_external_picker(program: &str, args: &[&str]) -> PickerAttempt {
    let result = tokio::process::Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await;
    match result {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PickerAttempt::Missing,
        Err(error) => PickerAttempt::Failed(error),
        Ok(output) => match parse_picker_output(&String::from_utf8_lossy(&output.stdout)) {
            Some(hex) => PickerAttempt::Picked(hex),
            None => PickerAttempt::Cancelled,
        },
    }
}
