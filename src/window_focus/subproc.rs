#[cfg(any(target_os = "linux", test))]
use std::collections::HashSet;
#[cfg(any(target_os = "linux", test))]
use std::collections::hash_map::DefaultHasher;
#[cfg(any(target_os = "linux", test))]
use std::hash::{Hash, Hasher};
#[cfg(any(target_os = "linux", test))]
use std::io::{ErrorKind, Read};
#[cfg(any(target_os = "linux", test))]
use std::process::{Child, Command, Stdio};
#[cfg(any(target_os = "linux", all(test, unix)))]
use std::sync::mpsc;
#[cfg(any(target_os = "linux", test))]
use std::sync::{Mutex, OnceLock};
#[cfg(any(target_os = "linux", test))]
use std::thread;
#[cfg(any(target_os = "linux", test))]
use std::time::{Duration, Instant};

const MAX_WINDOW_TEXT_CHARS: usize = 512;

#[cfg(any(target_os = "linux", test))]
const MAX_FOCUS_COMMAND_TIMEOUT: Duration = Duration::from_millis(500);
#[cfg(any(target_os = "linux", test))]
pub(in crate::window_focus) const MAX_FOCUS_STDOUT_BYTES: usize = 32 * 1024;
#[cfg(any(target_os = "linux", all(test, unix)))]
const MAX_FOCUS_DRAIN_BYTES: usize = 128 * 1024;
#[cfg(any(target_os = "linux", all(test, unix)))]
const READER_GRACE_AFTER_EXIT: Duration = Duration::from_millis(25);
#[cfg(any(target_os = "linux", test))]
const MAX_MISSING_BINARIES: usize = 64;

pub(in crate::window_focus) fn has_control_chars(raw: &str) -> bool {
    raw.chars().any(char::is_control)
}

/// Strips control characters, collapses line breaks/tabs to single spaces, trims,
/// and caps at 512 Unicode scalar values on a valid UTF-8 boundary.
pub(in crate::window_focus) fn sanitize_window_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !has_control_chars(trimmed) && trimmed.len() <= MAX_WINDOW_TEXT_CHARS {
        return Some(trimmed.to_owned());
    }
    let mut out = String::with_capacity(trimmed.len().min(MAX_WINDOW_TEXT_CHARS));
    let mut count = 0_usize;
    let mut prev_space = false;
    for ch in trimmed.chars() {
        if count >= MAX_WINDOW_TEXT_CHARS {
            break;
        }
        if matches!(ch, '\n' | '\r' | '\t') {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                count += 1;
                prev_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }
        prev_space = ch == ' ';
        out.push(ch);
        count += 1;
    }
    let cleaned = out.trim();
    (!cleaned.is_empty()).then(|| cleaned.to_owned())
}

/// Ensures dynamic positional arguments passed after `--` (or to tools without `--`)
/// cannot be interpreted as CLI option flags or contain control characters.
#[cfg(any(target_os = "linux", test))]
pub(in crate::window_focus) fn non_option_arg(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    (!trimmed.is_empty() && !trimmed.starts_with('-') && !has_control_chars(trimmed))
        .then_some(trimmed)
}

#[cfg(any(target_os = "linux", test))]
struct KillOnDrop(Option<Child>);

#[cfg(any(target_os = "linux", test))]
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct MissingBinCache {
    path_hash: u64,
    programs: HashSet<String>,
}

#[cfg(any(target_os = "linux", test))]
fn missing_bin_slot() -> &'static Mutex<MissingBinCache> {
    static SLOT: OnceLock<Mutex<MissingBinCache>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(MissingBinCache::default()))
}

#[cfg(any(target_os = "linux", test))]
pub(in crate::window_focus) fn path_fingerprint(raw: Option<&std::ffi::OsStr>) -> u64 {
    let mut hasher = DefaultHasher::new();
    match raw {
        Some(val) => val.as_encoded_bytes().hash(&mut hasher),
        None => 0_u8.hash(&mut hasher),
    }
    hasher.finish()
}

#[cfg(any(target_os = "linux", test))]
fn current_path_hash() -> u64 {
    path_fingerprint(std::env::var_os("PATH").as_deref())
}

#[cfg(any(target_os = "linux", test))]
pub(in crate::window_focus) fn is_known_missing_binary(path_hash: u64, program: &str) -> bool {
    let mut guard = missing_bin_slot()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if guard.path_hash != path_hash {
        guard.path_hash = path_hash;
        guard.programs.clear();
        return false;
    }
    guard.programs.contains(program)
}

#[cfg(any(target_os = "linux", test))]
pub(in crate::window_focus) fn record_missing_binary(path_hash: u64, program: &str) {
    let mut guard = missing_bin_slot()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if guard.path_hash != path_hash {
        guard.path_hash = path_hash;
        guard.programs.clear();
    }
    if guard.programs.len() >= MAX_MISSING_BINARIES {
        guard.programs.clear();
    }
    guard.programs.insert(program.to_owned());
}

#[cfg(any(target_os = "linux", test))]
pub(in crate::window_focus) fn read_bounded_stream<R: Read>(
    mut reader: R,
    max_bytes: usize,
    max_drain_bytes: usize,
) -> Vec<u8> {
    let mut output = Vec::new();
    let mut chunk = [0u8; 4096];
    while output.len() < max_bytes {
        let want = (max_bytes - output.len()).min(chunk.len());
        match reader.read(&mut chunk[..want]) {
            Ok(0) => return output,
            Ok(read_n) => output.extend_from_slice(&chunk[..read_n]),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return output,
        }
    }
    let mut drained = 0_usize;
    while drained < max_drain_bytes {
        let want = (max_drain_bytes - drained).min(chunk.len());
        match reader.read(&mut chunk[..want]) {
            Ok(0) => break,
            Ok(read_n) => drained += read_n,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    output
}

#[cfg(any(target_os = "linux", all(test, unix)))]
pub(in crate::window_focus) fn run_bounded_bytes(
    program: &str,
    args: &[&str],
    timeout: Duration,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    let trimmed = non_option_arg(program)?;
    if timeout.is_zero() {
        return None;
    }
    let budget = timeout.min(MAX_FOCUS_COMMAND_TIMEOUT);
    let path_hash = current_path_hash();
    if is_known_missing_binary(path_hash, trimmed) {
        return None;
    }

    let child = match Command::new(trimmed)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            if err.kind() == ErrorKind::NotFound {
                record_missing_binary(path_hash, trimmed);
            }
            return None;
        }
    };
    let mut guard = KillOnDrop(Some(child));
    let stdout = guard.0.as_mut()?.stdout.take()?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let bytes = read_bounded_stream(stdout, max_bytes, MAX_FOCUS_DRAIN_BYTES);
        let _ = tx.send(bytes);
    });

    let ok = wait_child_bounded(&mut guard, budget);
    if ok {
        let _ = guard.0.take();
        drop(guard);
        rx.recv_timeout(READER_GRACE_AFTER_EXIT).ok()
    } else {
        drop(guard);
        None
    }
}

#[cfg(all(target_os = "linux", not(test)))]
pub(in crate::window_focus) fn run_bounded_utf8(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Option<String> {
    let bytes = run_bounded_bytes(program, args, timeout, MAX_FOCUS_STDOUT_BYTES)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(any(target_os = "linux", test))]
pub(in crate::window_focus) fn run_status_bounded(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> bool {
    let Some(trimmed) = non_option_arg(program) else {
        return false;
    };
    if timeout.is_zero() {
        return false;
    }
    let budget = timeout.min(MAX_FOCUS_COMMAND_TIMEOUT);
    let path_hash = current_path_hash();
    if is_known_missing_binary(path_hash, trimmed) {
        return false;
    }
    let child = match Command::new(trimmed)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            if err.kind() == ErrorKind::NotFound {
                record_missing_binary(path_hash, trimmed);
            }
            return false;
        }
    };
    let mut guard = KillOnDrop(Some(child));
    let ok = wait_child_bounded(&mut guard, budget);
    if ok {
        let _ = guard.0.take();
    }
    ok
}

#[cfg(any(target_os = "linux", test))]
fn wait_child_bounded(guard: &mut KillOnDrop, budget: Duration) -> bool {
    let started = Instant::now();
    let mut sleep_ms = 1_u64;
    loop {
        let Some(child) = guard.0.as_mut() else {
            return false;
        };
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                let elapsed = started.elapsed();
                if elapsed >= budget {
                    return false;
                }
                let remaining = budget.saturating_sub(elapsed);
                thread::sleep(Duration::from_millis(sleep_ms).min(remaining));
                sleep_ms = (sleep_ms * 2).min(8);
            }
            Err(_) => return false,
        }
    }
}
