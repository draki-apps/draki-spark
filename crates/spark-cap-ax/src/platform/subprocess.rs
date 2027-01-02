//! Bounded subprocess execution and missing-tool negative caching for Linux Accessibility helpers.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::HashMap;
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

pub(crate) const LINUX_CMD_TIMEOUT: Duration = Duration::from_millis(600);
pub(crate) const MAX_LINUX_CMD_STDOUT_BYTES: usize = 256 * 1024;
pub(crate) const MISSING_TOOL_TTL: Duration = Duration::from_secs(30);
const PIPE_DRAIN_GRACE: Duration = Duration::from_millis(50);
const MAX_CACHED_TOOLS: usize = 32;
const POLL_START: Duration = Duration::from_millis(1);
const POLL_MAX: Duration = Duration::from_millis(8);

#[derive(Debug)]
pub(crate) struct ToolAvailabilityCache {
    missing_until: HashMap<String, Instant>,
    ttl: Duration,
    max_entries: usize,
}

impl ToolAvailabilityCache {
    pub(crate) fn new(ttl: Duration) -> Self {
        Self {
            missing_until: HashMap::new(),
            ttl,
            max_entries: MAX_CACHED_TOOLS,
        }
    }

    pub(crate) fn is_absent(&self, program: &str, now: Instant) -> bool {
        self.missing_until
            .get(program)
            .is_some_and(|until| now < *until)
    }

    pub(crate) fn mark_absent(&mut self, program: &str, now: Instant) {
        if program.is_empty() {
            return;
        }
        if !self.missing_until.contains_key(program) && self.missing_until.len() >= self.max_entries
        {
            self.missing_until.retain(|_, until| *until > now);
            if self.missing_until.len() >= self.max_entries
                && let Some(oldest) = self
                    .missing_until
                    .iter()
                    .min_by_key(|(_, until)| **until)
                    .map(|(k, _)| k.clone())
            {
                self.missing_until.remove(&oldest);
            }
        }
        self.missing_until
            .insert(program.to_owned(), now + self.ttl);
    }
}

/// Lightweight TTL cooldown flag avoiding repeated failing DBus probes.
pub(crate) struct CooldownFlag {
    until: Mutex<Option<Instant>>,
}

impl CooldownFlag {
    pub(crate) const fn new() -> Self {
        Self {
            until: Mutex::new(None),
        }
    }

    pub(crate) fn is_active(&self, now: Instant) -> bool {
        let guard = self.until.lock().unwrap_or_else(|e| e.into_inner());
        guard.is_some_and(|deadline| now < deadline)
    }

    pub(crate) fn trip(&self, now: Instant, ttl: Duration) {
        let mut guard = self.until.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(now + ttl);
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

fn global_tool_cache() -> &'static RwLock<ToolAvailabilityCache> {
    static CACHE: OnceLock<RwLock<ToolAvailabilityCache>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(ToolAvailabilityCache::new(MISSING_TOOL_TTL)))
}

pub(crate) fn run_linux_cmd(program: &str, args: &[&str]) -> Option<String> {
    run_linux_cmd_within(program, args, LINUX_CMD_TIMEOUT)
}

pub(crate) fn run_linux_cmd_within(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Option<String> {
    run_cmd_bounded(
        program,
        args,
        timeout,
        MAX_LINUX_CMD_STDOUT_BYTES,
        global_tool_cache(),
    )
}

fn validate_cmd_inputs(program: &str, args: &[&str]) -> bool {
    let trimmed = program.trim();
    if trimmed.is_empty() || program.contains('\0') || args.iter().any(|arg| arg.contains('\0')) {
        return false;
    }
    if program.contains(['/', '\\']) {
        let Ok(meta) = std::fs::symlink_metadata(Path::new(program)) else {
            return false;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return false;
        }
    }
    true
}

pub(crate) fn run_cmd_bounded(
    program: &str,
    args: &[&str],
    timeout: Duration,
    max_bytes: usize,
    tool_cache: &RwLock<ToolAvailabilityCache>,
) -> Option<String> {
    if !validate_cmd_inputs(program, args) {
        return None;
    }
    let now = Instant::now();
    {
        let cache = tool_cache.read().unwrap_or_else(|e| e.into_inner());
        if cache.is_absent(program, now) {
            return None;
        }
    }
    let spawned = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            if err.kind() == ErrorKind::NotFound {
                let mut cache = tool_cache.write().unwrap_or_else(|e| e.into_inner());
                cache.mark_absent(program, Instant::now());
            }
            return None;
        }
    };
    let mut guard = KillOnDrop {
        child: Some(spawned),
        armed: true,
    };
    let mut stdout = guard.child.as_mut()?.stdout.take()?;
    let truncated = Arc::new(AtomicBool::new(false));
    let reader_flag = Arc::clone(&truncated);
    let (tx, rx) = sync_channel(1);
    std::thread::spawn(move || {
        let bytes = read_capped_pipe(&mut stdout, max_bytes, &reader_flag);
        let _ = tx.send(bytes);
    });

    let deadline = Instant::now() + timeout;
    let mut poll = POLL_START;
    let status = loop {
        if truncated.load(Ordering::Relaxed) {
            break None;
        }
        let Some(child) = guard.child.as_mut() else {
            break None;
        };
        match child.try_wait() {
            Ok(Some(done)) => break Some(done),
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    break None;
                }
                std::thread::sleep(poll.min(deadline.saturating_duration_since(now)));
                poll = (poll * 2).min(POLL_MAX);
            }
            Err(_) => break None,
        }
    };
    let clean_exit = status.is_some_and(|s| s.success()) && !truncated.load(Ordering::Relaxed);
    if status.is_some() && !truncated.load(Ordering::Relaxed) {
        guard.armed = false;
    }
    drop(guard);
    if !clean_exit {
        return None;
    }
    let out = rx.recv_timeout(PIPE_DRAIN_GRACE).ok()?;
    if truncated.load(Ordering::Relaxed) {
        return None;
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

fn read_capped_pipe(pipe: &mut impl Read, max_bytes: usize, truncated: &AtomicBool) -> Vec<u8> {
    let mut out = Vec::with_capacity(max_bytes.min(8192));
    let mut chunk = [0_u8; 8192];
    loop {
        if out.len() >= max_bytes {
            let mut probe = [0_u8; 1];
            match pipe.read(&mut probe) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    truncated.store(true, Ordering::Relaxed);
                    break;
                }
            }
        }
        let room = (max_bytes - out.len()).min(chunk.len());
        match pipe.read(&mut chunk[..room]) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&chunk[..n]),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    out
}
