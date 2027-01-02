use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Context;

static ATOMIC_WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let Some(raw_name) = path.file_name().filter(|name| !name.is_empty()) else {
        anyhow::bail!("atomic write target has no file name");
    };
    if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create parent directory for {}", shorten_path(path)))?;
    }
    let file_name = raw_name.to_string_lossy();
    let seq = ATOMIC_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let tmp_path = path.with_file_name(format!(".{file_name}.{pid}.{seq}.tmp"));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp_path)?;
        file.write_all(bytes)?;
        file.flush()
    })();

    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("write {}", shorten_path(&tmp_path)));
    }
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("rename into {}", shorten_path(path)));
    }
    Ok(())
}

pub fn shorten_path(path: &Path) -> String {
    let home = dirs::home_dir();
    shorten_path_with_home(path, home.as_deref())
}

pub(crate) fn shorten_path_with_home(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home.filter(|dir| !dir.as_os_str().is_empty() && dir.parent().is_some())
        && let Ok(stripped) = path.strip_prefix(home)
    {
        if stripped.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~/{}", stripped.display());
    }
    path.display().to_string()
}
