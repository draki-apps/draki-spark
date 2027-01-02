use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{ErrorKind, Read};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Upper bound on any single summon-time helper subprocess so an unresponsive
/// Finder, X11, D-Bus, or shell query can never stall launcher paint.
pub(super) const MAX_SUMMON_COMMAND_TIMEOUT: Duration = Duration::from_millis(800);
/// Maximum retained stdout bytes per summon subprocess (128 KiB).
pub(super) const MAX_COMMAND_STDOUT_BYTES: usize = 128 * 1024;
/// Extra bytes drained and discarded after hitting `MAX_COMMAND_STDOUT_BYTES`
/// so mildly verbose commands exit cleanly without triggering `SIGPIPE`.
pub(super) const MAX_COMMAND_DRAIN_BYTES: usize = 256 * 1024;

const READER_GRACE_AFTER_EXIT: Duration = Duration::from_millis(25);
const MAX_MISSING_BINARY_ENTRIES: usize = 128;

struct KillOnDrop(Option<Child>);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Default)]
struct MissingBinaryCache {
    path_hash: u64,
    programs: HashSet<String>,
}

fn missing_binary_slot() -> &'static Mutex<MissingBinaryCache> {
    static CACHE: OnceLock<Mutex<MissingBinaryCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(MissingBinaryCache::default()))
}

pub(super) fn path_fingerprint(raw_path: Option<&std::ffi::OsStr>) -> u64 {
    let mut hasher = DefaultHasher::new();
    match raw_path {
        Some(val) => val.as_encoded_bytes().hash(&mut hasher),
        None => 0_u8.hash(&mut hasher),
    }
    hasher.finish()
}

fn current_path_hash() -> u64 {
    path_fingerprint(std::env::var_os("PATH").as_deref())
}

pub(super) fn is_known_missing_binary(path_hash: u64, program: &str) -> bool {
    let mut guard = missing_binary_slot()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if guard.path_hash != path_hash {
        guard.path_hash = path_hash;
        guard.programs.clear();
        return false;
    }
    guard.programs.contains(program)
}

pub(super) fn record_missing_binary(path_hash: u64, program: &str) {
    let mut guard = missing_binary_slot()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if guard.path_hash != path_hash {
        guard.path_hash = path_hash;
        guard.programs.clear();
    }
    if guard.programs.len() >= MAX_MISSING_BINARY_ENTRIES {
        guard.programs.clear();
    }
    guard.programs.insert(program.to_owned());
}

/// Reads at most `max_bytes` from `reader` into memory, then drains up to
/// `max_drain_bytes` into a fixed stack buffer before closing `reader`.
pub(super) fn read_bounded_stream<R: Read>(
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

pub(super) fn run_command_bounded(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    timeout: Duration,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    let trimmed = program.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) || timeout.is_zero() {
        return None;
    }
    let budget = timeout.min(MAX_SUMMON_COMMAND_TIMEOUT);
    let path_hash = current_path_hash();
    if is_known_missing_binary(path_hash, trimmed) {
        return None;
    }

    let mut command = Command::new(trimmed);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (key, val) in envs {
        command.env(key, val);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let child = match command.spawn() {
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
        let bytes = read_bounded_stream(stdout, max_bytes, MAX_COMMAND_DRAIN_BYTES);
        let _ = tx.send(bytes);
    });

    let started = Instant::now();
    let mut sleep_ms = 1_u64;
    let status = loop {
        let Some(proc_child) = guard.0.as_mut() else {
            break None;
        };
        match proc_child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                let elapsed = started.elapsed();
                if elapsed >= budget {
                    break None;
                }
                let remaining = budget.saturating_sub(elapsed);
                thread::sleep(Duration::from_millis(sleep_ms).min(remaining));
                sleep_ms = (sleep_ms * 2).min(8);
            }
            Err(_) => break None,
        }
    };

    if status.is_some_and(|st| st.success()) {
        let _ = guard.0.take();
        drop(guard);
        rx.recv_timeout(READER_GRACE_AFTER_EXIT).ok()
    } else {
        drop(guard);
        None
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::io::{self, Cursor, Read};
    use std::time::Duration;
    #[cfg(unix)]
    use std::time::Instant;

    use super::{
        is_known_missing_binary, path_fingerprint, read_bounded_stream, record_missing_binary,
        run_command_bounded,
    };

    struct InterruptedOnceReader {
        data: Vec<u8>,
        pos: usize,
        interrupted: bool,
    }

    impl Read for InterruptedOnceReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;
                return Err(io::Error::new(io::ErrorKind::Interrupted, "eintr"));
            }
            if self.pos >= self.data.len() {
                return Ok(0);
            }
            let n = (self.data.len() - self.pos).min(buf.len());
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    #[test]
    fn read_bounded_stream_caps_output_and_survives_eintr() {
        let payload: Vec<u8> = (0..10_000).map(|idx| (idx % 251) as u8).collect();
        let capped = read_bounded_stream(Cursor::new(&payload), 1024, 4096);
        assert_eq!(capped.len(), 1024);
        assert_eq!(&capped[..], &payload[..1024]);

        let exact = read_bounded_stream(Cursor::new(&payload[..512]), 512, 0);
        assert_eq!(exact, &payload[..512]);

        let reader = InterruptedOnceReader {
            data: b"spark-context".to_vec(),
            pos: 0,
            interrupted: false,
        };
        assert_eq!(read_bounded_stream(reader, 64, 64), b"spark-context");
    }

    #[test]
    fn missing_binary_cache_tracks_not_found_and_resets_on_path_change() {
        let hash_a = path_fingerprint(Some(OsStr::new("/usr/bin:/bin")));
        let hash_b = path_fingerprint(Some(OsStr::new("/usr/local/bin:/usr/bin:/bin")));
        assert_ne!(hash_a, hash_b);

        let missing_name = "spark-nonexistent-helper-bin-0da04acc";
        assert!(
            run_command_bounded(missing_name, &[], &[], Duration::from_millis(50), 1024).is_none()
        );
        record_missing_binary(hash_a, missing_name);
        assert!(is_known_missing_binary(hash_a, missing_name));
        assert!(!is_known_missing_binary(hash_b, missing_name));
        assert!(
            run_command_bounded("bad\0program", &[], &[], Duration::from_millis(50), 1024)
                .is_none()
        );
        assert!(run_command_bounded("   ", &[], &[], Duration::from_millis(50), 1024).is_none());
        assert!(run_command_bounded("sh", &[], &[], Duration::ZERO, 1024).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn subprocess_timeout_reaps_hung_child_even_with_inherited_stdout_pipe() {
        let started = Instant::now();
        // Background subshell holds stdout open while parent sleeps past timeout.
        let out = run_command_bounded(
            "/bin/sh",
            &["-c", "(sleep 2) & sleep 2"],
            &[],
            Duration::from_millis(60),
            4096,
        );
        assert!(out.is_none());
        assert!(
            started.elapsed() < Duration::from_millis(600),
            "hung child or leaked stdout pipe stalled summon for {:?}",
            started.elapsed()
        );

        let noisy = run_command_bounded(
            "/bin/sh",
            &["-c", "head -c 8192 /dev/zero"],
            &[],
            Duration::from_millis(300),
            512,
        )
        .expect("bounded zero bytes");
        assert_eq!(noisy.len(), 512);
    }
}
