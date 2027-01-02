//! Bounded `osascript` runner. The child is killed on drop if it outlives 350ms,
//! and pipe readers drain over bounded channels so leaked grandchild FDs never stall summon.

use std::io::{ErrorKind, Read};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;

use crate::catalog::{ActiveBrowserTab, BrowserSpec, BrowserTab};
use crate::html::{ActiveTabPage, MAX_EXTRACTED_HTML_BYTES, split_extraction};
use crate::parse::{parse_active_tab, parse_tab_list};
use crate::script;

use super::macos_running::is_running;

const APPLESCRIPT_TIMEOUT: Duration = Duration::from_millis(350);
const PIPE_DRAIN_GRACE: Duration = Duration::from_millis(40);
const MAX_TAB_BYTES: usize = 1024 * 1024;
const MAX_STDERR_BYTES: usize = 16 * 1024;

pub(super) fn list_tabs(spec: BrowserSpec) -> Vec<BrowserTab> {
    if !is_running(spec.bundle_id, spec.app_name) {
        return Vec::new();
    }
    let Some(script) = script::list_script(spec) else {
        return Vec::new();
    };
    let Ok(output) = run_osascript(&script, MAX_TAB_BYTES) else {
        return Vec::new();
    };
    parse_tab_list(&output, spec.id, spec.name, spec.bundle_id)
}

pub(super) fn active_tab(spec: BrowserSpec) -> Option<ActiveBrowserTab> {
    if !is_running(spec.bundle_id, spec.app_name) {
        return None;
    }
    let script = script::active_script(spec)?;
    let output = run_osascript(&script, MAX_TAB_BYTES).ok()?;
    parse_active_tab(&output, spec.id, spec.name, spec.bundle_id)
}

pub(super) fn focus(spec: BrowserSpec, window_index: u32, tab_index: u32) -> anyhow::Result<()> {
    if window_index == 0 || tab_index == 0 {
        anyhow::bail!("invalid tab target");
    }
    if !is_running(spec.bundle_id, spec.app_name) {
        anyhow::bail!("{} is not running", spec.name);
    }
    let script = script::focus_script(spec, window_index, tab_index)
        .context("invalid browser application name")?;
    run_osascript(&script, MAX_TAB_BYTES)?;
    Ok(())
}

pub(super) fn page_html(spec: BrowserSpec) -> Option<ActiveTabPage> {
    if !is_running(spec.bundle_id, spec.app_name) {
        return None;
    }
    let script = script::page_script(spec)?;
    let output = run_osascript(&script, MAX_EXTRACTED_HTML_BYTES).ok()?;
    let page = split_extraction(&output);
    if page.html.trim().is_empty() {
        None
    } else {
        Some(page)
    }
}

struct KillOnDrop {
    child: Option<Child>,
    armed: bool,
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn run_osascript(script: &str, max_bytes: usize) -> anyhow::Result<String> {
    if script.is_empty() || script.contains('\0') {
        anyhow::bail!("invalid osascript source");
    }
    let mut spawned = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("failed to run osascript")?;
    let mut stdout = spawned.stdout.take().context("osascript stdout")?;
    let mut stderr = spawned.stderr.take().context("osascript stderr")?;
    let truncated = Arc::new(AtomicBool::new(false));
    let stdout_flag = Arc::clone(&truncated);
    let (out_tx, out_rx) = sync_channel(1);
    let (err_tx, err_rx) = sync_channel(1);
    thread::spawn(move || {
        let _ = out_tx.send(read_capped(&mut stdout, max_bytes, &stdout_flag));
    });
    thread::spawn(move || {
        let _ = err_tx.send(read_capped(
            &mut stderr,
            MAX_STDERR_BYTES,
            &AtomicBool::new(false),
        ));
    });

    let mut guard = KillOnDrop {
        child: Some(spawned),
        armed: true,
    };
    let started = Instant::now();
    let finished = loop {
        if truncated.load(Ordering::Relaxed) {
            break None;
        }
        let Some(process) = guard.child.as_mut() else {
            break None;
        };
        match process.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= APPLESCRIPT_TIMEOUT => break None,
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(err) => {
                drop(guard);
                return Err(err).context("osascript wait");
            }
        }
    };
    if finished.is_some() && !truncated.load(Ordering::Relaxed) {
        guard.armed = false;
    }
    drop(guard);
    if truncated.load(Ordering::Relaxed) {
        anyhow::bail!("osascript output exceeded the limit");
    }
    let Some(status) = finished else {
        anyhow::bail!("osascript timed out");
    };
    let stdout = out_rx
        .recv_timeout(PIPE_DRAIN_GRACE)
        .context("osascript stdout drain timed out")?;
    if truncated.load(Ordering::Relaxed) || stdout.len() > max_bytes {
        anyhow::bail!("osascript output exceeded the limit");
    }
    if !status.success() {
        let stderr = err_rx.recv_timeout(PIPE_DRAIN_GRACE).unwrap_or_default();
        let detail = String::from_utf8_lossy(&stderr);
        anyhow::bail!(
            "osascript exited with an error: {}",
            spark_plugin_sdk::util::truncate_chars(detail.trim(), 180)
        );
    }
    String::from_utf8(stdout).context("osascript output was not utf-8")
}

fn read_capped(pipe: &mut impl Read, max: usize, truncated: &AtomicBool) -> Vec<u8> {
    let mut buf = [0_u8; 8_192];
    let mut out = Vec::with_capacity(max.min(8_192));
    loop {
        if out.len() >= max {
            let mut probe = [0_u8; 1];
            match pipe.read(&mut probe) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    truncated.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
        let room = (max - out.len()).min(buf.len());
        match pipe.read(&mut buf[..room]) {
            Ok(0) => break,
            Ok(read) => out.extend_from_slice(&buf[..read]),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    out
}
