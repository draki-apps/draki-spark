#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::Context;
use tokio_util::sync::CancellationToken;

use super::command_util;

pub(crate) fn read_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    if (wayland || command_util::command_on_path("wl-paste"))
        && let Some(image) = read_wl_paste()
    {
        return Some(image);
    }
    read_xclip()
}

pub(crate) fn recognize(path: &Path) -> anyhow::Result<String> {
    match command_util::recognize_tesseract(path)? {
        Some(text) => Ok(text),
        None => Ok(String::new()),
    }
}

pub(crate) fn ocr_backend_available() -> bool {
    command_util::command_on_path("tesseract")
}

pub(super) async fn capture(
    out_path: PathBuf,
    cancel: CancellationToken,
) -> anyhow::Result<Option<PathBuf>> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let x11 = std::env::var_os("DISPLAY").is_some();
    let mut shots = Vec::new();
    if wayland || !x11 {
        shots.push(Shot::Grim);
    }
    shots.extend([Shot::Spectacle, Shot::Gnome, Shot::Xfce, Shot::Import]);
    let mut attempted = false;
    let mut last_failure = None;
    for shot in shots {
        if cancel.is_cancelled() {
            let _ = std::fs::remove_file(&out_path);
            return Ok(None);
        }
        match run_shot(shot, &out_path, &cancel).await? {
            CaptureResult::Saved(path) => return Ok(Some(path)),
            CaptureResult::Cancelled => return Ok(None),
            CaptureResult::Unavailable => {}
            CaptureResult::Failed(message) => {
                attempted = true;
                last_failure = Some(message);
            }
        }
    }
    let _ = std::fs::remove_file(&out_path);
    if !attempted {
        let session = if wayland {
            "Wayland"
        } else if x11 {
            "X11"
        } else {
            "headless"
        };
        anyhow::bail!(
            "no screenshot tool is installed for {session}; install one of: grim and slurp (Wayland), spectacle, gnome-screenshot, xfce4-screenshooter, or ImageMagick import"
        );
    }
    if let Some(message) = last_failure {
        anyhow::bail!("screen capture failed: {message}");
    }
    Ok(None)
}

#[derive(Clone, Copy)]
enum Shot {
    Grim,
    Spectacle,
    Gnome,
    Xfce,
    Import,
}

enum CaptureResult {
    Saved(PathBuf),
    Cancelled,
    Unavailable,
    Failed(String),
}

fn read_wl_paste() -> Option<(Vec<u8>, u32, u32)> {
    let mut command = std::process::Command::new("wl-paste");
    command
        .args(["--no-newline", "--type", "image/png"])
        .stdin(Stdio::null());
    read_png_command(&mut command)
}

fn read_xclip() -> Option<(Vec<u8>, u32, u32)> {
    let mut command = std::process::Command::new("xclip");
    command
        .args(["-selection", "clipboard", "-t", "image/png", "-o"])
        .stdin(Stdio::null());
    read_png_command(&mut command)
}

fn read_png_command(command: &mut std::process::Command) -> Option<(Vec<u8>, u32, u32)> {
    let output = command_util::output_with_timeout(command, Duration::from_millis(1500)).ok()?;
    if !output.status.success() {
        return None;
    }
    let (width, height) = super::png_dimensions(&output.stdout)?;
    Some((output.stdout, width, height))
}

async fn run_shot(
    shot: Shot,
    out_path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<CaptureResult> {
    if !shot_available(shot) {
        return Ok(CaptureResult::Unavailable);
    }
    match shot {
        Shot::Grim => capture_grim(out_path, cancel).await,
        Shot::Spectacle => {
            let mut command = tokio::process::Command::new("spectacle");
            command.args(["-r", "-b", "-n", "-o"]).arg(out_path);
            run_interactive(command, out_path, cancel, "spectacle").await
        }
        Shot::Gnome => {
            let mut command = tokio::process::Command::new("gnome-screenshot");
            command.args(["-a", "-f"]).arg(out_path);
            run_interactive(command, out_path, cancel, "gnome-screenshot").await
        }
        Shot::Xfce => {
            let mut command = tokio::process::Command::new("xfce4-screenshooter");
            command.args(["-r", "-s"]).arg(out_path);
            run_interactive(command, out_path, cancel, "xfce4-screenshooter").await
        }
        Shot::Import => {
            let mut command = tokio::process::Command::new("import");
            command.arg(out_path);
            run_interactive(command, out_path, cancel, "import").await
        }
    }
}

fn shot_available(shot: Shot) -> bool {
    match shot {
        Shot::Grim => {
            command_util::command_on_path("grim") && command_util::command_on_path("slurp")
        }
        Shot::Spectacle => command_util::command_on_path("spectacle"),
        Shot::Gnome => command_util::command_on_path("gnome-screenshot"),
        Shot::Xfce => command_util::command_on_path("xfce4-screenshooter"),
        Shot::Import => command_util::command_on_path("import"),
    }
}

async fn capture_grim(
    out_path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<CaptureResult> {
    let mut command = tokio::process::Command::new("slurp");
    let ended = run_child(&mut command, cancel).await?;
    let collected = match ended {
        ChildEnd::Missing => return Ok(CaptureResult::Unavailable),
        ChildEnd::Cancelled => {
            let _ = std::fs::remove_file(out_path);
            return Ok(CaptureResult::Cancelled);
        }
        ChildEnd::Finished(collected) => collected,
    };
    let geometry = String::from_utf8_lossy(&collected.stdout);
    let geometry = geometry.lines().next().unwrap_or_default().trim();
    if collected.status.success()
        && !geometry.is_empty()
        && !geometry.starts_with('-')
        && !geometry.contains('\0')
    {
        let mut grim = tokio::process::Command::new("grim");
        grim.arg("-g").arg(geometry).arg(out_path);
        let ended = run_child(&mut grim, cancel).await?;
        return match ended {
            ChildEnd::Cancelled => {
                let _ = std::fs::remove_file(out_path);
                Ok(CaptureResult::Cancelled)
            }
            ChildEnd::Finished(_) if super::captured_png(out_path) => {
                Ok(CaptureResult::Saved(out_path.to_path_buf()))
            }
            ChildEnd::Missing => Ok(CaptureResult::Failed("grim is not installed".to_string())),
            ChildEnd::Finished(grim_result) => {
                let detail = String::from_utf8_lossy(&grim_result.stderr);
                let detail = detail.trim();
                let status = grim_result.status;
                let message = if detail.is_empty() {
                    format!("grim exited with {status}")
                } else {
                    format!("grim: {detail}")
                };
                Ok(CaptureResult::Failed(message))
            }
        };
    }
    let detail = String::from_utf8_lossy(&collected.stderr);
    let detail = detail.trim();
    if collected.elapsed < Duration::from_millis(500) && !detail.is_empty() {
        return Ok(CaptureResult::Failed(format!("slurp: {detail}")));
    }
    let _ = std::fs::remove_file(out_path);
    Ok(CaptureResult::Cancelled)
}

async fn run_interactive(
    mut command: tokio::process::Command,
    out_path: &Path,
    cancel: &CancellationToken,
    name: &str,
) -> anyhow::Result<CaptureResult> {
    let ended = run_child(&mut command, cancel).await?;
    Ok(match ended {
        ChildEnd::Missing => CaptureResult::Unavailable,
        ChildEnd::Cancelled => {
            let _ = std::fs::remove_file(out_path);
            CaptureResult::Cancelled
        }
        ChildEnd::Finished(collected) => {
            if super::captured_png(out_path) {
                CaptureResult::Saved(out_path.to_path_buf())
            } else if collected.elapsed < Duration::from_millis(500) {
                let detail = String::from_utf8_lossy(&collected.stderr);
                let detail = detail.trim();
                let status = collected.status;
                let message = if detail.is_empty() {
                    format!("{name} exited with {status}")
                } else {
                    format!("{name}: {detail}")
                };
                CaptureResult::Failed(message)
            } else {
                let _ = std::fs::remove_file(out_path);
                CaptureResult::Cancelled
            }
        }
    })
}

struct Collected {
    status: std::process::ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    elapsed: Duration,
}

enum ChildEnd {
    Finished(Collected),
    Cancelled,
    Missing,
}

async fn run_child(
    command: &mut tokio::process::Command,
    cancel: &CancellationToken,
) -> anyhow::Result<ChildEnd> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ChildEnd::Missing);
        }
        Err(err) => return Err(err.into()),
    };
    let started = std::time::Instant::now();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = tokio::io::AsyncReadExt::read_to_end(&mut pipe, &mut buf).await;
        }
        buf
    });
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = tokio::io::AsyncReadExt::read_to_end(&mut pipe, &mut buf).await;
        }
        buf
    });
    let status = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            stdout_task.abort();
            stderr_task.abort();
            let _ = child.start_kill();
            let _ = child.wait().await;
            return Ok(ChildEnd::Cancelled);
        }
        status = child.wait() => status.context("failed to wait for screenshot tool")?,
    };
    let stdout = stdout_task.await.unwrap_or_default();
    let stderr = stderr_task.await.unwrap_or_default();
    if cancel.is_cancelled() {
        return Ok(ChildEnd::Cancelled);
    }
    Ok(ChildEnd::Finished(Collected {
        status,
        stdout,
        stderr,
        elapsed: started.elapsed(),
    }))
}
