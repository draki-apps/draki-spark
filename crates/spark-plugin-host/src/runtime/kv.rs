use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use super::HostInner;
use super::setup::lock;

pub(crate) const MAX_KV_KEY_BYTES: usize = 1_024;
pub(crate) const MAX_KV_VALUE_BYTES: usize = 65_536;
pub(crate) const MAX_KV_KEYS_PER_PLUGIN: usize = 256;
pub(crate) const MAX_KV_TOTAL_BYTES_PER_PLUGIN: usize = 512 * 1_024;
const MAX_KV_FILE_BYTES: u64 = 2 * 1_024 * 1_024;
const MAX_PLUGIN_ID_BYTES: usize = 128;

static KV_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
struct CachedKv {
    entries: BTreeMap<String, String>,
    total_bytes: usize,
}

impl CachedKv {
    fn from_entries(entries: BTreeMap<String, String>) -> Self {
        let total_bytes = entries.iter().map(|(k, v)| k.len() + v.len()).sum();
        Self {
            entries,
            total_bytes,
        }
    }
}

pub(super) struct PluginKvBucket {
    cache: Mutex<Option<CachedKv>>,
    write_lock: Mutex<()>,
}

impl PluginKvBucket {
    fn new() -> Self {
        Self {
            cache: Mutex::new(None),
            write_lock: Mutex::new(()),
        }
    }
}

impl HostInner {
    fn kv_bucket(&self, sanitized_id: &str) -> Arc<PluginKvBucket> {
        let mut map = lock(&self.kv);
        if let Some(existing) = map.get(sanitized_id) {
            return Arc::clone(existing);
        }
        Arc::clone(
            map.entry(sanitized_id.to_owned())
                .or_insert_with(|| Arc::new(PluginKvBucket::new())),
        )
    }

    #[cfg(test)]
    pub(super) fn kv_is_cached(&self, plugin_id: &str) -> bool {
        let id = sanitize_id(plugin_id);
        let bucket = {
            let guard = lock(&self.kv);
            guard.get(&id).cloned()
        };
        bucket.is_some_and(|b| lock(&b.cache).is_some())
    }

    /// Fast O(1) in-memory lookup returning `Some(result)` when already cached or key is invalid,
    /// or `None` when a cold disk load is required.
    pub(super) fn kv_try_get_cached(&self, plugin_id: &str, key: &str) -> Option<Option<String>> {
        if key.is_empty() || key.len() > MAX_KV_KEY_BYTES || key.contains('\0') {
            return Some(None);
        }
        let id = sanitize_id(plugin_id);
        let bucket = {
            let guard = lock(&self.kv);
            guard.get(&id).cloned()?
        };
        let cache = lock(&bucket.cache);
        cache.as_ref().map(|state| state.entries.get(key).cloned())
    }

    pub(super) fn kv_get(&self, plugin_id: &str, key: &str) -> Option<String> {
        if let Some(hit) = self.kv_try_get_cached(plugin_id, key) {
            return hit;
        }
        let id = sanitize_id(plugin_id);
        let bucket = self.kv_bucket(&id);
        let _writer = lock(&bucket.write_lock);
        {
            let cache = lock(&bucket.cache);
            if let Some(state) = cache.as_ref() {
                return state.entries.get(key).cloned();
            }
        }
        let loaded = CachedKv::from_entries(read_kv_file(&self.kv_path(&id)));
        let found = loaded.entries.get(key).cloned();
        *lock(&bucket.cache) = Some(loaded);
        found
    }

    pub(super) fn kv_set(&self, plugin_id: &str, key: &str, value: &str) -> Result<(), String> {
        validate_kv_pair(key, value)?;
        let id = sanitize_id(plugin_id);
        let path = self.kv_path(&id);
        let bucket = self.kv_bucket(&id);
        let _writer = lock(&bucket.write_lock);

        let mut current = {
            let cache = lock(&bucket.cache);
            cache.clone()
        }
        .unwrap_or_else(|| CachedKv::from_entries(read_kv_file(&path)));

        let existing_len = current.entries.get(key).map(|val| key.len() + val.len());
        if existing_len.is_none() && current.entries.len() >= MAX_KV_KEYS_PER_PLUGIN {
            return Err(format!(
                "kv key count limit exceeded ({MAX_KV_KEYS_PER_PLUGIN})"
            ));
        }
        let new_total = current
            .total_bytes
            .saturating_sub(existing_len.unwrap_or(0))
            .saturating_add(key.len())
            .saturating_add(value.len());
        if new_total > MAX_KV_TOTAL_BYTES_PER_PLUGIN {
            return Err(format!(
                "kv total storage limit exceeded ({MAX_KV_TOTAL_BYTES_PER_PLUGIN} bytes)"
            ));
        }

        current.entries.insert(key.to_string(), value.to_string());
        current.total_bytes = new_total;
        write_kv_file(&path, &current.entries)?;
        *lock(&bucket.cache) = Some(current);
        Ok(())
    }

    pub(super) fn kv_path(&self, plugin_id: &str) -> PathBuf {
        self.data_dir.join(plugin_id).join("kv.json")
    }
}

fn validate_kv_pair(key: &str, value: &str) -> Result<(), String> {
    if key.is_empty() {
        return Err("kv key must not be empty".to_string());
    }
    if key.contains('\0') {
        return Err("kv key must not contain NUL bytes".to_string());
    }
    if key.len() > MAX_KV_KEY_BYTES {
        return Err(format!("kv key exceeds {MAX_KV_KEY_BYTES} bytes"));
    }
    if value.len() > MAX_KV_VALUE_BYTES {
        return Err(format!("kv value exceeds {MAX_KV_VALUE_BYTES} bytes"));
    }
    Ok(())
}

pub(super) fn read_kv_file(path: &Path) -> BTreeMap<String, String> {
    let Ok(sym_meta) = std::fs::symlink_metadata(path) else {
        return BTreeMap::new();
    };
    if sym_meta.file_type().is_symlink()
        || !sym_meta.is_file()
        || sym_meta.len() > MAX_KV_FILE_BYTES
    {
        return BTreeMap::new();
    }
    let Ok(file) = std::fs::File::open(path) else {
        return BTreeMap::new();
    };
    let mut bytes = Vec::with_capacity(usize::try_from(sym_meta.len()).unwrap_or(0));
    if file
        .take(MAX_KV_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_KV_FILE_BYTES
    {
        return BTreeMap::new();
    }
    let Ok(raw_map) = serde_json::from_slice::<BTreeMap<String, String>>(&bytes) else {
        return BTreeMap::new();
    };
    let mut filtered = BTreeMap::new();
    let mut total_bytes = 0usize;
    for (key, value) in raw_map {
        if key.is_empty()
            || key.contains('\0')
            || key.len() > MAX_KV_KEY_BYTES
            || value.len() > MAX_KV_VALUE_BYTES
            || filtered.len() >= MAX_KV_KEYS_PER_PLUGIN
        {
            continue;
        }
        let next_total = total_bytes
            .saturating_add(key.len())
            .saturating_add(value.len());
        if next_total > MAX_KV_TOTAL_BYTES_PER_PLUGIN {
            break;
        }
        total_bytes = next_total;
        filtered.insert(key, value);
    }
    filtered
}

pub(super) fn write_kv_file(
    path: &Path,
    snapshot: &BTreeMap<String, String>,
) -> Result<(), String> {
    let body = serde_json::to_vec_pretty(snapshot).map_err(|err| err.to_string())?;
    write_kv_bytes(path, &body)
}

fn write_kv_bytes(path: &Path, body: &[u8]) -> Result<(), String> {
    if let Ok(sym) = std::fs::symlink_metadata(path)
        && sym.file_type().is_symlink()
    {
        return Err("kv target must not be a symlink".to_string());
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        if let Ok(sym) = std::fs::symlink_metadata(parent)
            && sym.file_type().is_symlink()
        {
            return Err("kv directory must not be a symlink".to_string());
        }
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))
                .map_err(|err| err.to_string())?;
        }
    }
    let mut file_name = path
        .file_name()
        .ok_or_else(|| format!("kv path has no file name: {}", path.display()))?
        .to_os_string();
    let seq = KV_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    file_name.push(format!(".tmp.{}.{seq}", std::process::id()));
    let temporary = path.with_file_name(file_name);
    if let Err(err) = write_kv_temporary(&temporary, body) {
        let _ = std::fs::remove_file(&temporary);
        return Err(err);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) =
            std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o600))
        {
            let _ = std::fs::remove_file(&temporary);
            return Err(err.to_string());
        }
    }
    if let Err(err) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(err.to_string());
    }
    Ok(())
}

fn write_kv_temporary(path: &Path, body: &[u8]) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|err| err.to_string())?;
    file.write_all(body).map_err(|err| err.to_string())?;
    file.sync_all().map_err(|err| err.to_string())?;
    Ok(())
}

pub(super) fn sanitize_id(plugin_id: &str) -> String {
    let mut safe = String::with_capacity(plugin_id.len().min(MAX_PLUGIN_ID_BYTES));
    for ch in plugin_id.chars() {
        if safe.len() >= MAX_PLUGIN_ID_BYTES {
            break;
        }
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            safe.push(ch);
        } else {
            safe.push('_');
        }
    }
    if safe.trim_matches('.').is_empty() {
        "plugin".to_string()
    } else {
        safe
    }
}

#[cfg(test)]
#[path = "kv_tests.rs"]
mod tests;
