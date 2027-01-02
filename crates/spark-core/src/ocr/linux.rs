#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::command_util::{self, safe_cli_path_arg};
use super::guard::{MAX_OCR_IMAGE_BYTES, MAX_OCR_STDERR_BYTES, validate_clipboard_png_bytes};
use super::linux_child::{ChildEnd, run_child};
use super::portal::{
    GJS_PORTAL_SCREENSHOT, PORTAL_CAPTURE_TIMEOUT, PORTAL_UNAVAILABLE_EXIT, PY_PORTAL_SCREENSHOT,
    PortalScreenshotOutcome, cleanup_portal_stdout_file, is_gnome_session, parse_file_uri_to_path,
    parse_portal_screenshot_response, relocate_and_cleanup_portal_file,
};

const CAPTURE_CHILD_TIMEOUT: Duration = Duration::from_secs(60);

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
    let gnome = is_gnome_session();
    let mut shots = vec![Shot::Portal];
    if gnome {
        shots.push(Shot::Gnome);
        if wayland || !x11 {
            shots.push(Shot::Grim);
        }
        shots.extend([Shot::Spectacle, Shot::Xfce, Shot::Import]);
    } else {
        if wayland || !x11 {
            shots.push(Shot::Grim);
        }
        shots.extend([Shot::Gnome, Shot::Spectacle, Shot::Xfce, Shot::Import]);
    }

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
            "no screenshot tool is installed for {session}; enable `xdg-desktop-portal` (`org.freedesktop.portal.Screenshot`) or install one of: gnome-screenshot, grim and slurp (Wayland), spectacle, xfce4-screenshooter, or ImageMagick import"
        );
    }
    if let Some(message) = last_failure {
        anyhow::bail!("screen capture failed: {message}");
    }
    Ok(None)
}

#[derive(Clone, Copy)]
enum Shot {
    Portal,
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
    let output = command_util::output_with_timeout_bounded(
        command,
        Duration::from_millis(1500),
        MAX_OCR_IMAGE_BYTES as usize,
        MAX_OCR_STDERR_BYTES,
    )
    .ok()?;
    if !output.status.success() || output.stdout_truncated {
        return None;
    }
    validate_clipboard_png_bytes(output.stdout)
}

async fn run_shot(
    shot: Shot,
    out_path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<CaptureResult> {
    if !shot_available(shot) {
        return Ok(CaptureResult::Unavailable);
    }
    let safe_out = safe_cli_path_arg(out_path);
    match shot {
        Shot::Portal => capture_portal(out_path, cancel).await,
        Shot::Grim => capture_grim(out_path, cancel).await,
        Shot::Spectacle => {
            let mut command = tokio::process::Command::new("spectacle");
            command
                .args(["-r", "-b", "-n", "-o"])
                .arg(safe_out.as_ref());
            run_interactive(command, out_path, cancel, "spectacle").await
        }
        Shot::Gnome => {
            let mut command = tokio::process::Command::new("gnome-screenshot");
            command.args(["-a", "-f"]).arg(safe_out.as_ref());
            run_interactive(command, out_path, cancel, "gnome-screenshot").await
        }
        Shot::Xfce => {
            let mut command = tokio::process::Command::new("xfce4-screenshooter");
            command.args(["-r", "-s"]).arg(safe_out.as_ref());
            run_interactive(command, out_path, cancel, "xfce4-screenshooter").await
        }
        Shot::Import => {
            let mut command = tokio::process::Command::new("import");
            command.arg(safe_out.as_ref());
            run_interactive(command, out_path, cancel, "import").await
        }
    }
}

fn shot_available(shot: Shot) -> bool {
    match shot {
        Shot::Portal => {
            (std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
                || std::env::var_os("WAYLAND_DISPLAY").is_some()
                || std::env::var_os("DISPLAY").is_some())
                && (command_util::command_on_path("gjs")
                    || command_util::command_on_path("python3"))
        }
        Shot::Grim => {
            command_util::command_on_path("grim") && command_util::command_on_path("slurp")
        }
        Shot::Spectacle => command_util::command_on_path("spectacle"),
        Shot::Gnome => command_util::command_on_path("gnome-screenshot"),
        Shot::Xfce => command_util::command_on_path("xfce4-screenshooter"),
        Shot::Import => command_util::command_on_path("import"),
    }
}

async fn capture_portal(
    out_path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<CaptureResult> {
    for (program, script) in [
        ("gjs", GJS_PORTAL_SCREENSHOT),
        ("python3", PY_PORTAL_SCREENSHOT),
    ] {
        if !command_util::command_on_path(program) {
            continue;
        }
        let mut command = tokio::process::Command::new(program);
        command.args(["-c", script]);
        match run_child(&mut command, cancel, PORTAL_CAPTURE_TIMEOUT).await? {
            ChildEnd::Missing => continue,
            ChildEnd::TimedOut => {
                let _ = std::fs::remove_file(out_path);
                return Ok(CaptureResult::Failed(format!(
                    "xdg-desktop-portal Screenshot timed out after {}s",
                    PORTAL_CAPTURE_TIMEOUT.as_secs()
                )));
            }
            ChildEnd::Cancelled(partial_stdout) => {
                cleanup_portal_stdout_file(&partial_stdout);
                let _ = std::fs::remove_file(out_path);
                return Ok(CaptureResult::Cancelled);
            }
            ChildEnd::Finished(collected) => {
                if collected.status.code() == Some(PORTAL_UNAVAILABLE_EXIT)
                    || !collected.status.success()
                {
                    continue;
                }
                let text = String::from_utf8_lossy(&collected.stdout);
                match parse_portal_screenshot_response(&text) {
                    PortalScreenshotOutcome::Cancelled => {
                        let _ = std::fs::remove_file(out_path);
                        return Ok(CaptureResult::Cancelled);
                    }
                    PortalScreenshotOutcome::Unavailable | PortalScreenshotOutcome::Malformed => {
                        continue;
                    }
                    PortalScreenshotOutcome::SavedUri(uri) => {
                        let Some(portal_path) = parse_file_uri_to_path(&uri) else {
                            return Ok(CaptureResult::Failed(
                                "xdg-desktop-portal returned an invalid screenshot file URI"
                                    .to_owned(),
                            ));
                        };
                        if let Err(err) = relocate_and_cleanup_portal_file(&portal_path, out_path) {
                            let _ = std::fs::remove_file(out_path);
                            return Ok(CaptureResult::Failed(format!(
                                "failed to read portal screenshot: {err}"
                            )));
                        }
                        if super::captured_png(out_path) {
                            return Ok(CaptureResult::Saved(out_path.to_path_buf()));
                        }
                        return Ok(CaptureResult::Failed(
                            "xdg-desktop-portal screenshot was not a valid PNG".to_owned(),
                        ));
                    }
                }
            }
        }
    }
    Ok(CaptureResult::Unavailable)
}

async fn capture_grim(
    out_path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<CaptureResult> {
    let mut command = tokio::process::Command::new("slurp");
    let ended = run_child(&mut command, cancel, CAPTURE_CHILD_TIMEOUT).await?;
    let collected = match ended {
        ChildEnd::Missing => return Ok(CaptureResult::Unavailable),
        ChildEnd::Cancelled(_) => {
            let _ = std::fs::remove_file(out_path);
            return Ok(CaptureResult::Cancelled);
        }
        ChildEnd::TimedOut => {
            let _ = std::fs::remove_file(out_path);
            return Ok(CaptureResult::Failed("slurp timed out".to_owned()));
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
        let safe_out = safe_cli_path_arg(out_path);
        let mut grim = tokio::process::Command::new("grim");
        grim.arg("-g").arg(geometry).arg(safe_out.as_ref());
        let ended = run_child(&mut grim, cancel, CAPTURE_CHILD_TIMEOUT).await?;
        return match ended {
            ChildEnd::Cancelled(_) => {
                let _ = std::fs::remove_file(out_path);
                Ok(CaptureResult::Cancelled)
            }
            ChildEnd::TimedOut => {
                let _ = std::fs::remove_file(out_path);
                Ok(CaptureResult::Failed("grim timed out".to_owned()))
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
    let ended = run_child(&mut command, cancel, CAPTURE_CHILD_TIMEOUT).await?;
    Ok(match ended {
        ChildEnd::Missing => CaptureResult::Unavailable,
        ChildEnd::Cancelled(_) => {
            let _ = std::fs::remove_file(out_path);
            CaptureResult::Cancelled
        }
        ChildEnd::TimedOut => {
            let _ = std::fs::remove_file(out_path);
            CaptureResult::Failed(format!("{name} timed out"))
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
