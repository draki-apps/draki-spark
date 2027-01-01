use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::UNIX_EPOCH;

use anyhow::Context;

use crate::pathutil::is_credential_file;
use crate::scope::{Access, Intent};
use crate::types::{FsDirEntry, FsScope, FsStat};
use crate::{MAX_CHUNK_BYTES, MAX_READ_BYTES};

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
        if is_credential_file(&child) && scope.authorize(&child, Intent::Stat).is_err() {
            continue;
        }
        let meta = item
            .metadata()
            .with_context(|| format!("stat {}", child.display()))?;
        entries.push(FsDirEntry {
            name: name.to_string_lossy().into_owned(),
            is_dir: meta.is_dir(),
            is_file: meta.is_file(),
            size: meta.len(),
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
    let mut buf = Vec::new();
    file.take(cap as u64).read_to_end(&mut buf)?;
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
    let mut buf = Vec::new();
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

fn write_atomic(path: &Path, data: &[u8], mode_0600: bool) -> anyhow::Result<()> {
    let file_name = path
        .file_name()
        .context("path has no file name")?
        .to_os_string();
    let mut tmp_name = file_name;
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let result = write_tmp(&tmp, data, mode_0600).and_then(|_| {
        std::fs::rename(&tmp, path).with_context(|| format!("rename into {}", path.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_tmp(tmp: &Path, data: &[u8], mode_0600: bool) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        if mode_0600 {
            options.mode(0o600);
        }
        let mut file = options
            .open(tmp)
            .with_context(|| format!("write {}", tmp.display()))?;
        file.write_all(data)?;
        if mode_0600 {
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        file.sync_all()?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = mode_0600;
        std::fs::write(tmp, data).with_context(|| format!("write {}", tmp.display()))
    }
}
