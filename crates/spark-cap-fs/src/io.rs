use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use anyhow::Context;

use crate::scope::{Access, Intent};
use crate::types::{FsDirEntry, FsScope, FsStat};
use crate::{MAX_CHUNK_BYTES, MAX_READ_BYTES};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Authorizes `path` against `scope` with [`Intent::Write`] and returns the resolved target path.
pub fn fs_authorize_write(scope: &FsScope, path: impl AsRef<Path>) -> anyhow::Result<PathBuf> {
    scope
        .authorize(path.as_ref(), Intent::Write)
        .map(|access| access.path)
}

pub fn fs_stat(scope: &FsScope, path: impl AsRef<Path>) -> anyhow::Result<FsStat> {
    let access = scope.authorize(path.as_ref(), Intent::Stat)?;
    stat_path(&access)
}

pub fn fs_list_dir(
    scope: &FsScope,
    path: impl AsRef<Path>,
    max_entries: usize,
) -> anyhow::Result<Vec<FsDirEntry>> {
    let access = scope.authorize(path.as_ref(), Intent::Read)?;
    let meta = std::fs::metadata(&access.path)
        .with_context(|| format!("stat {}", access.path.display()))?;
    if !meta.is_dir() {
        anyhow::bail!("not a directory");
    }
    let mut entries = Vec::new();
    if max_entries == 0 {
        return Ok(entries);
    }
    for item in std::fs::read_dir(&access.path)
        .with_context(|| format!("list {}", access.path.display()))?
    {
        if entries.len() >= max_entries {
            break;
        }
        let item = item?;
        let name = item.file_name();
        let child = access.path.join(&name);
        let Ok(child_access) = scope.authorize(&child, Intent::Stat) else {
            continue;
        };
        let (is_dir, is_file, size) = if child_access.exists {
            match std::fs::metadata(&child_access.path) {
                Ok(meta) => (meta.is_dir(), meta.is_file(), meta.len()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => (false, false, 0),
                Err(err) => {
                    return Err(err).with_context(|| format!("stat {}", child.display()));
                }
            }
        } else {
            (false, false, 0)
        };
        entries.push(FsDirEntry {
            name: name.to_string_lossy().into_owned(),
            is_dir,
            is_file,
            size,
        });
    }
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(entries)
}

pub fn fs_read_bytes(
    scope: &FsScope,
    path: impl AsRef<Path>,
    max_bytes: usize,
) -> anyhow::Result<Vec<u8>> {
    let access = scope.authorize(path.as_ref(), Intent::Read)?;
    let file = open_file(&access)?;
    let cap = max_bytes.min(MAX_READ_BYTES);
    let len = file.metadata()?.len();
    if len > cap as u64 {
        anyhow::bail!("file exceeds {cap} byte read cap");
    }
    let initial = usize::try_from(len.min(cap as u64))
        .unwrap_or(0)
        .min(64 * 1024);
    let mut buf = Vec::with_capacity(initial);
    let limit = (cap as u64).saturating_add(1);
    file.take(limit).read_to_end(&mut buf)?;
    if buf.len() > cap {
        anyhow::bail!("file exceeds {cap} byte read cap");
    }
    Ok(buf)
}

pub fn fs_read_chunk(
    scope: &FsScope,
    path: impl AsRef<Path>,
    offset: u64,
    len: usize,
) -> anyhow::Result<Vec<u8>> {
    if len > MAX_CHUNK_BYTES {
        anyhow::bail!("chunk exceeds {MAX_CHUNK_BYTES} byte cap");
    }
    let access = scope.authorize(path.as_ref(), Intent::Read)?;
    let mut file = open_file(&access)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut buf = Vec::with_capacity(len.min(64 * 1024));
    file.take(len as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

pub fn fs_write_bytes(
    scope: &FsScope,
    path: impl AsRef<Path>,
    data: &[u8],
    mode_0600: bool,
) -> anyhow::Result<()> {
    let requested = path.as_ref();
    let first = scope.authorize(requested, Intent::Write)?;
    if let Some(parent) = first.path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    let access = scope.authorize(requested, Intent::Write)?;
    if access.path != first.path {
        anyhow::bail!("path changed during write");
    }
    if access.exists && std::fs::metadata(&access.path)?.is_dir() {
        anyhow::bail!("cannot write a directory");
    }
    write_atomic(&access.path, data, mode_0600)
}

fn open_file(access: &Access) -> anyhow::Result<File> {
    let meta = std::fs::metadata(&access.path)
        .with_context(|| format!("stat {}", access.path.display()))?;
    if !meta.is_file() {
        anyhow::bail!("not a file");
    }
    File::open(&access.path).with_context(|| format!("open {}", access.path.display()))
}

fn stat_path(access: &Access) -> anyhow::Result<FsStat> {
    if !access.exists {
        return Ok(FsStat {
            exists: false,
            is_dir: false,
            is_file: false,
            size: 0,
            modified_ms: None,
        });
    }
    let meta = std::fs::metadata(&access.path)
        .with_context(|| format!("stat {}", access.path.display()))?;
    Ok(FsStat {
        exists: true,
        is_dir: meta.is_dir(),
        is_file: meta.is_file(),
        size: meta.len(),
        modified_ms: modified_ms(&meta),
    })
}

fn modified_ms(meta: &std::fs::Metadata) -> Option<i64> {
    let modified = meta.modified().ok()?;
    let millis = modified.duration_since(UNIX_EPOCH).ok()?.as_millis();
    i64::try_from(millis).ok()
}

pub(crate) fn atomic_tmp_name(file_name: &std::ffi::OsStr) -> OsString {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let mut tmp_name = OsString::from(".");
    tmp_name.push(file_name);
    tmp_name.push(format!(".{pid}.{seq}.tmp"));
    tmp_name
}

fn write_atomic(path: &Path, data: &[u8], mode_0600: bool) -> anyhow::Result<()> {
    let file_name = path.file_name().context("path has no file name")?;
    let tmp = path.with_file_name(atomic_tmp_name(file_name));
    let result = write_tmp(&tmp, data, mode_0600).and_then(|_| {
        std::fs::rename(&tmp, path).with_context(|| format!("rename into {}", path.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(unix)]
pub(crate) const fn unix_o_nofollow() -> i32 {
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    ))]
    {
        0x0100
    }
    #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
    {
        0o100000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm"))
    ))]
    {
        0o400000
    }
    #[cfg(not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "linux"
    )))]
    {
        0
    }
}

pub(crate) fn write_tmp(tmp: &Path, data: &[u8], mode_0600: bool) -> anyhow::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if mode_0600 {
            options.mode(0o600);
        }
        let nofollow = unix_o_nofollow();
        if nofollow != 0 {
            options.custom_flags(nofollow);
        }
    }
    #[cfg(not(unix))]
    let _ = mode_0600;
    let mut file = options
        .open(tmp)
        .with_context(|| format!("write {}", tmp.display()))?;
    file.write_all(data)?;
    #[cfg(unix)]
    if mode_0600 {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.sync_all()?;
    Ok(())
}
