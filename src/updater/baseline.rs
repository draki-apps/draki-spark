use std::fs;
use std::path::{Path, PathBuf};

use draki_plugin_updater::{DEFAULT_MAX_ARTIFACT_BYTES, UpdaterError, compute_sha256_hex};
use serde::{Deserialize, Serialize};

use super::package::{install_io, sanitize_artifact_filename, unsafe_filename, write_atomic};

pub(in crate::updater) const BASELINE_DIR_NAME: &str = "baseline";
pub(in crate::updater) const BASELINE_METADATA_FILE: &str = "baseline.json";
const MAX_BASELINE_METADATA_BYTES: u64 = 64 * 1024;

/// Metadata persisted alongside the cached baseline update package so future
/// differential downloads only diff against a verified archive for the active
/// Spark version and platform.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineMetadata {
    pub version: String,
    pub platform: String,
    pub sha256: String,
    pub filename: String,
}

/// Bounded 1-archive baseline package cache under `<updates_root>/baseline/`.
#[derive(Debug, Clone)]
pub struct BaselineCache {
    dir: PathBuf,
}

impl BaselineCache {
    pub fn new(updates_root: impl Into<PathBuf>) -> Self {
        Self {
            dir: updates_root.into().join(BASELINE_DIR_NAME),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn metadata_path(&self) -> PathBuf {
        self.dir.join(BASELINE_METADATA_FILE)
    }

    /// Atomically persists `bytes` and [`BaselineMetadata`], removing any older
    /// baseline archive so disk usage stays bounded to a single package.
    pub fn store(
        &self,
        version: &str,
        platform: &str,
        filename: &str,
        bytes: &[u8],
    ) -> Result<BaselineMetadata, UpdaterError> {
        let safe_filename = validate_baseline_filename(filename)?;
        let version = version.trim();
        let platform = platform.trim();
        if version.is_empty() || platform.is_empty() {
            return Err(UpdaterError::InstallFailed(
                "baseline version and platform must not be empty".to_owned(),
            ));
        }
        let byte_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if byte_len == 0 || byte_len > DEFAULT_MAX_ARTIFACT_BYTES {
            return Err(UpdaterError::InstallFailed(format!(
                "baseline package size {byte_len} is outside supported bounds"
            )));
        }

        let metadata = BaselineMetadata {
            version: version.to_owned(),
            platform: platform.to_owned(),
            sha256: compute_sha256_hex(bytes),
            filename: safe_filename.clone(),
        };
        let encoded = serde_json::to_vec_pretty(&metadata).map_err(|err| {
            UpdaterError::InstallFailed(format!("failed to encode baseline metadata: {err}"))
        })?;

        self.repair_corrupt_dir_entry();
        if self.write_pair(&safe_filename, bytes, &encoded).is_err() {
            self.clear();
            self.write_pair(&safe_filename, bytes, &encoded)?;
        }
        self.prune_except(&safe_filename);
        Ok(metadata)
    }

    fn write_pair(
        &self,
        safe_filename: &str,
        bytes: &[u8],
        encoded_meta: &[u8],
    ) -> Result<(), UpdaterError> {
        write_atomic(&self.dir, safe_filename, bytes)?;
        write_atomic(&self.dir, BASELINE_METADATA_FILE, encoded_meta)?;
        Ok(())
    }

    fn repair_corrupt_dir_entry(&self) {
        if let Ok(meta) = fs::symlink_metadata(&self.dir)
            && (meta.file_type().is_symlink() || !meta.file_type().is_dir())
        {
            remove_entry(&self.dir);
        }
        if let Ok(meta) = fs::symlink_metadata(self.metadata_path())
            && (meta.file_type().is_symlink() || meta.file_type().is_dir())
        {
            remove_entry(&self.metadata_path());
        }
    }

    /// Reads [`BaselineMetadata`] if present and valid JSON.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn read_metadata(&self) -> Option<BaselineMetadata> {
        let meta_path = self.metadata_path();
        let meta = fs::symlink_metadata(&meta_path).ok()?;
        if !meta.file_type().is_file()
            || meta.len() == 0
            || meta.len() > MAX_BASELINE_METADATA_BYTES
        {
            return None;
        }
        let raw = fs::read(&meta_path).ok()?;
        serde_json::from_slice(&raw).ok()
    }

    /// Returns the cached archive bytes only when metadata matches
    /// `expected_version` and `expected_platform` and the on-disk archive passes
    /// filename, file-type, size, and SHA-256 checks. Corrupt or interrupted
    /// baseline files self-heal via removal so subsequent updates never stall.
    pub fn load_matching(
        &self,
        expected_version: &str,
        expected_platform: &str,
    ) -> Option<Vec<u8>> {
        let Ok(dir_meta) = fs::symlink_metadata(&self.dir) else {
            return None;
        };
        if dir_meta.file_type().is_symlink() || !dir_meta.file_type().is_dir() {
            remove_entry(&self.dir);
            return None;
        }
        let meta_path = self.metadata_path();
        let Ok(meta_stat) = fs::symlink_metadata(&meta_path) else {
            self.clear();
            return None;
        };
        if !meta_stat.file_type().is_file()
            || meta_stat.len() == 0
            || meta_stat.len() > MAX_BASELINE_METADATA_BYTES
        {
            self.clear();
            return None;
        }
        let Ok(meta_bytes) = fs::read(&meta_path) else {
            self.clear();
            return None;
        };
        let Ok(metadata) = serde_json::from_slice::<BaselineMetadata>(&meta_bytes) else {
            self.clear();
            return None;
        };
        let Ok(safe_filename) = validate_baseline_filename(&metadata.filename) else {
            self.clear();
            return None;
        };
        if !is_valid_sha256_hex(metadata.sha256.trim()) {
            self.clear();
            return None;
        }
        self.prune_except(&safe_filename);

        let archive_path = self.dir.join(&safe_filename);
        let Ok(fs_meta) = fs::symlink_metadata(&archive_path) else {
            self.clear();
            return None;
        };
        if !fs_meta.file_type().is_file()
            || fs_meta.len() == 0
            || fs_meta.len() > DEFAULT_MAX_ARTIFACT_BYTES
        {
            self.clear();
            return None;
        }
        if metadata.version.trim() != expected_version.trim()
            || metadata.platform.trim() != expected_platform.trim()
        {
            return None;
        }
        let Ok(bytes) = fs::read(&archive_path) else {
            self.clear();
            return None;
        };
        let byte_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if byte_len == 0
            || byte_len > DEFAULT_MAX_ARTIFACT_BYTES
            || !compute_sha256_hex(&bytes).eq_ignore_ascii_case(metadata.sha256.trim())
        {
            self.clear();
            return None;
        }
        Some(bytes)
    }

    fn prune_except(&self, keep_archive: &str) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                remove_entry(&entry.path());
                continue;
            };
            if name == BASELINE_METADATA_FILE || name == keep_archive {
                continue;
            }
            remove_entry(&entry.path());
        }
    }

    fn clear(&self) {
        remove_entry(&self.dir);
    }
}

fn is_valid_sha256_hex(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_baseline_filename(filename: &str) -> Result<String, UpdaterError> {
    let safe = sanitize_artifact_filename(filename)?;
    if safe.eq_ignore_ascii_case(BASELINE_METADATA_FILE) {
        return Err(unsafe_filename(filename));
    }
    Ok(safe)
}

fn remove_entry(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

/// Resolves the Spark updater cache root from explicit overrides,
/// `SPARK_CONFIG_DIR`, or the OS cache directory (`<cache_dir>/spark/updates`).
pub(in crate::updater) fn resolve_updates_root_from(
    explicit_root: Option<&Path>,
    spark_config_dir: Option<&str>,
    system_cache_dir: Option<PathBuf>,
) -> Result<PathBuf, UpdaterError> {
    if let Some(root) = explicit_root {
        return Ok(root.to_path_buf());
    }
    if let Some(config_dir) = spark_config_dir
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
    {
        return Ok(PathBuf::from(config_dir).join("updates"));
    }
    let cache_dir = system_cache_dir
        .ok_or_else(|| UpdaterError::InstallFailed("cache directory is unavailable".to_owned()))?;
    Ok(cache_dir.join("spark").join("updates"))
}

pub(in crate::updater) struct DefaultUpdatesRoot {
    path: PathBuf,
    #[cfg(test)]
    cleanup_on_drop: bool,
}

impl DefaultUpdatesRoot {
    pub(in crate::updater) fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
impl Drop for DefaultUpdatesRoot {
    fn drop(&mut self) {
        if !self.cleanup_on_drop {
            return;
        }
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(in crate::updater) fn resolve_default_updates_root() -> Result<DefaultUpdatesRoot, UpdaterError>
{
    #[cfg(test)]
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static DEFAULT_CACHE_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = DEFAULT_CACHE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|dur| dur.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "spark-updater-default-cache-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&path).map_err(install_io)?;
        Ok(DefaultUpdatesRoot {
            path,
            cleanup_on_drop: true,
        })
    }
    #[cfg(not(test))]
    {
        let _ = install_io;
        let spark_config_dir = std::env::var("SPARK_CONFIG_DIR").ok();
        let path = resolve_updates_root_from(None, spark_config_dir.as_deref(), dirs::cache_dir())?;
        Ok(DefaultUpdatesRoot { path })
    }
}
