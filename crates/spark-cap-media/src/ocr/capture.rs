//! Screen-region capture with strict timeout, validation, and temp-PNG cleanup.

use std::future::Future;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use tokio_util::sync::CancellationToken;

pub(crate) const CAPTURE_TIMEOUT: Duration = Duration::from_secs(60);
const DRAIN_GRACE: Duration = Duration::from_millis(500);
const MAX_STAGED_CAPTURES: usize = 4;
const MAX_CAPTURE_PNG_BYTES: usize = 64 * 1024 * 1024;

static CAPTURE_SEQ: AtomicU64 = AtomicU64::new(1);

struct CancelOnDrop(CancellationToken);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

struct RemoveOnDrop(Option<PathBuf>);

impl RemoveOnDrop {
    fn new(path: PathBuf) -> Self {
        Self(Some(path))
    }
}

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Captures a screen region into a validated, process-private temporary PNG.
///
/// Any raw temporary PNG created by the platform tool is unconditionally deleted on
/// cancellation, timeout, invalid PNG output, or relocation into the private staging dir.
pub async fn capture_screen_region_png(
    cancel: CancellationToken,
) -> anyhow::Result<Option<PathBuf>> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    let staging = default_staging_dir()?;
    capture_with_runner(cancel, CAPTURE_TIMEOUT, &staging, |token| {
        spark_core::ocr::capture_screen_region_png(token)
    })
    .await
}

pub(crate) fn default_staging_dir() -> anyhow::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("spark-media-capture-{}", std::process::id()));
    ensure_private_dir(&dir)?;
    Ok(dir)
}

async fn capture_with_runner<F, Fut>(
    cancel: CancellationToken,
    timeout: Duration,
    staging_dir: &Path,
    runner: F,
) -> anyhow::Result<Option<PathBuf>>
where
    F: FnOnce(CancellationToken) -> Fut,
    Fut: Future<Output = anyhow::Result<Option<PathBuf>>>,
{
    if cancel.is_cancelled() {
        return Ok(None);
    }
    ensure_private_dir(staging_dir)?;
    let child_token = CancellationToken::new();
    let _cancel_guard = CancelOnDrop(child_token.clone());
    let fut = runner(child_token.clone());
    tokio::pin!(fut);

    let outcome = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            child_token.cancel();
            if let Ok(Ok(Some(late_path))) = tokio::time::timeout(DRAIN_GRACE, &mut fut).await {
                let _ = std::fs::remove_file(late_path);
            }
            return Ok(None);
        }
        _ = tokio::time::sleep(timeout) => {
            child_token.cancel();
            if let Ok(Ok(Some(late_path))) = tokio::time::timeout(DRAIN_GRACE, &mut fut).await {
                let _ = std::fs::remove_file(late_path);
            }
            anyhow::bail!("screen capture timed out after {}s", timeout.as_secs());
        }
        res = &mut fut => res,
    };

    let Some(raw_path) = outcome? else {
        return Ok(None);
    };
    let _raw_cleanup = RemoveOnDrop::new(raw_path.clone());
    if cancel.is_cancelled() {
        return Ok(None);
    }
    let staged = stage_valid_png(&raw_path, staging_dir)?;
    sweep_old_captures(staging_dir, MAX_STAGED_CAPTURES);
    Ok(staged)
}

fn ensure_private_dir(dir: &Path) -> anyhow::Result<()> {
    if !dir.exists() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true).mode(0o700);
            builder
                .create(dir)
                .with_context(|| format!("create capture dir {}", dir.display()))?;
        }
        #[cfg(not(unix))]
        {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("create capture dir {}", dir.display()))?;
        }
    }
    let meta = std::fs::symlink_metadata(dir)
        .with_context(|| format!("stat capture dir {}", dir.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        anyhow::bail!("capture staging path is not a regular directory");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("chmod capture dir {}", dir.display()))?;
    }
    Ok(())
}

fn stage_valid_png(raw_path: &Path, staging_dir: &Path) -> anyhow::Result<Option<PathBuf>> {
    let meta = match std::fs::symlink_metadata(raw_path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(|| format!("stat {}", raw_path.display())),
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() == 0 {
        return Ok(None);
    }
    if meta.len() > MAX_CAPTURE_PNG_BYTES as u64 {
        anyhow::bail!("captured image exceeds 64 MiB safety cap");
    }
    let bytes = std::fs::read(raw_path).with_context(|| format!("read {}", raw_path.display()))?;
    if spark_core::ocr::png_dimensions(&bytes).is_none() {
        return Ok(None);
    }
    let seq = CAPTURE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dest = staging_dir.join(format!("capture-{seq:012}-{nanos}.png"));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(&dest)
        .with_context(|| format!("stage capture {}", dest.display()))?;
    if let Err(err) = file.write_all(&bytes) {
        drop(file);
        let _ = std::fs::remove_file(&dest);
        return Err(err).with_context(|| format!("write staged capture {}", dest.display()));
    }
    Ok(Some(dest))
}

fn sweep_old_captures(staging_dir: &Path, keep: usize) {
    let Ok(read_dir) = std::fs::read_dir(staging_dir) else {
        return;
    };
    let mut files: Vec<((SystemTime, std::ffi::OsString), PathBuf)> = read_dir
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let key = (meta.modified().unwrap_or(UNIX_EPOCH), entry.file_name());
            Some((key, path))
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|entry| std::cmp::Reverse(entry.0.clone()));
    for (_, old_path) in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(old_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID_1X1_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[tokio::test]
    async fn capture_cleans_up_raw_png_on_success_corrupt_timeout_and_sweeps_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let raw_dir = tmp.path().join("raw");
        let stage_dir = tmp.path().join("stage");
        std::fs::create_dir_all(&raw_dir).unwrap();

        // 1. Corrupt/non-PNG file is deleted and yields None without leaving anything in stage_dir.
        let bad_raw = raw_dir.join("corrupt.png");
        std::fs::write(&bad_raw, b"not-a-png").unwrap();
        let bad_clone = bad_raw.clone();
        let out = capture_with_runner(
            CancellationToken::new(),
            Duration::from_secs(1),
            &stage_dir,
            |_| async move { Ok(Some(bad_clone)) },
        )
        .await
        .unwrap();
        assert!(out.is_none());
        assert!(!bad_raw.exists(), "corrupt raw PNG must be deleted");

        // 2a. Timeout cancels child token, drains runner cleanup, and leaves zero staged files.
        let hung_raw = raw_dir.join("hung.png");
        let hung_clone = hung_raw.clone();
        let err = capture_with_runner(
            CancellationToken::new(),
            Duration::from_millis(50),
            &stage_dir,
            |child_cancel| async move {
                std::fs::write(&hung_clone, VALID_1X1_PNG).unwrap();
                child_cancel.cancelled().await;
                let _ = std::fs::remove_file(&hung_clone);
                Ok(None)
            },
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("timed out"), "{err}");
        assert!(!hung_raw.exists(), "timed-out raw PNG must be cleaned up");
        assert_eq!(std::fs::read_dir(&stage_dir).unwrap().count(), 0);

        // 2b. In-flight parent cancellation cancels child token, cleans up raw PNG, and returns Ok(None).
        let cancel = CancellationToken::new();
        let cancel_trigger = cancel.clone();
        let cancelled_raw = raw_dir.join("cancelled.png");
        let cancelled_clone = cancelled_raw.clone();
        let cancelled_out = capture_with_runner(
            cancel,
            Duration::from_secs(5),
            &stage_dir,
            move |child_cancel| async move {
                std::fs::write(&cancelled_clone, VALID_1X1_PNG).unwrap();
                cancel_trigger.cancel();
                child_cancel.cancelled().await;
                let _ = std::fs::remove_file(&cancelled_clone);
                Ok(None)
            },
        )
        .await
        .unwrap();
        assert!(cancelled_out.is_none());
        assert!(
            !cancelled_raw.exists(),
            "cancelled raw PNG must be cleaned up"
        );

        // 3. Valid PNGs relocate to private stage_dir (0700/0600), delete raw_path, and keep newest 4.
        let base_time = SystemTime::now() - Duration::from_secs(600);
        let mut staged_paths = Vec::new();
        for idx in 0..6_u64 {
            let raw = raw_dir.join(format!("shot-{idx}.png"));
            std::fs::write(&raw, VALID_1X1_PNG).unwrap();
            let raw_clone = raw.clone();
            let staged = capture_with_runner(
                CancellationToken::new(),
                Duration::from_secs(1),
                &stage_dir,
                |_| async move { Ok(Some(raw_clone)) },
            )
            .await
            .unwrap()
            .expect("valid PNG staged");
            assert!(!raw.exists(), "raw PNG must be removed after staging");
            assert!(staged.is_file());
            std::fs::File::options()
                .write(true)
                .open(&staged)
                .unwrap()
                .set_modified(base_time + Duration::from_secs(idx * 10))
                .unwrap();
            staged_paths.push(staged);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = std::fs::metadata(&stage_dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
            let file_mode = std::fs::metadata(&staged_paths[5])
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(file_mode, 0o600);
        }
        assert_eq!(
            std::fs::read_dir(&stage_dir).unwrap().count(),
            MAX_STAGED_CAPTURES
        );
        assert!(!staged_paths[0].exists(), "oldest capture 0 must be swept");
        assert!(!staged_paths[1].exists(), "oldest capture 1 must be swept");
        for kept in &staged_paths[2..6] {
            assert!(
                kept.is_file(),
                "newest capture {} must survive",
                kept.display()
            );
        }
    }
}
