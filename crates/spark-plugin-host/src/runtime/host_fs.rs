use std::path::Path;

use super::StoreState;
use super::draki::spark_plugin::types::{FsDirEntry, FsStat as WitStat};
use super::setup::lock;
use spark_cap_fs::{self, FsScope, MAX_CHUNK_BYTES, MAX_READ_BYTES};

const LIST_CAP: usize = 1_000;
const SQL_ROWS: usize = 500;

impl StoreState {
    pub(super) fn require_cap(&self, cap: &str) -> Result<(), String> {
        self.guard
            .require_capability(cap)
            .map_err(|err| err.to_string())
    }

    pub(super) fn fs_scope(&self) -> FsScope {
        self.read_scope()
    }

    fn broad_scope(&self) -> FsScope {
        let context = lock(&self.host.active_context);
        let config = lock(&self.host.config_dir);
        self.guard.build_fs_scope(
            context.active_dir.as_deref(),
            &context.selected_files,
            &config,
            &self.host.cache_dir,
        )
    }

    fn read_scope(&self) -> FsScope {
        let Some(exact) = &self.call_ctx.delegated_read_path else {
            return self.broad_scope();
        };
        let config = lock(&self.host.config_dir).clone();
        let mut allowed = vec![exact.display().to_string()];
        if self.cache_granted() {
            allowed.push("$CACHE".to_string());
        }
        spark_cap_fs::FsScope::new(allowed, config, self.host.cache_dir.clone())
    }

    fn cache_granted(&self) -> bool {
        spark_cap_fs::fs_stat(&self.broad_scope(), &self.host.cache_dir).is_ok()
    }

    fn deny_delegated_write(&self, path: &str) -> Result<(), String> {
        let Some(exact) = &self.call_ctx.delegated_read_path else {
            return Ok(());
        };
        if same_path(path, exact) {
            return Err("writes to the delegated file are forbidden".to_string());
        }
        Ok(())
    }

    pub(super) fn stat_path(&self, path: &str) -> Result<WitStat, String> {
        self.require_cap("fs:read")?;
        let stat = spark_cap_fs::fs_stat(&self.fs_scope(), path).map_err(|err| err.to_string())?;
        Ok(WitStat {
            exists: stat.exists,
            is_dir: stat.is_dir,
            is_file: stat.is_file,
            size: stat.size,
            modified_ms: u64::try_from(stat.modified_ms.unwrap_or(0).max(0)).unwrap_or(0),
        })
    }

    pub(super) fn list_dir(&self, path: &str) -> Result<Vec<FsDirEntry>, String> {
        self.require_cap("fs:read")?;
        let entries = spark_cap_fs::fs_list_dir(&self.fs_scope(), path, LIST_CAP)
            .map_err(|err| err.to_string())?;
        let root = Path::new(path);
        Ok(entries
            .into_iter()
            .map(|entry| FsDirEntry {
                path: root.join(&entry.name).display().to_string(),
                name: entry.name,
                is_dir: entry.is_dir,
                size: entry.size,
            })
            .collect())
    }

    pub(super) fn read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.require_cap("fs:read")?;
        spark_cap_fs::fs_read_bytes(&self.fs_scope(), path, MAX_READ_BYTES)
            .map_err(|err| err.to_string())
    }

    pub(super) fn read_chunk(&self, path: &str, offset: u64, len: u32) -> Result<Vec<u8>, String> {
        self.require_cap("fs:read")?;
        let len = usize::try_from(len).unwrap_or(MAX_CHUNK_BYTES);
        spark_cap_fs::fs_read_chunk(&self.fs_scope(), path, offset, len)
            .map_err(|err| err.to_string())
    }

    pub(super) fn write_bytes(
        &self,
        path: &str,
        data: &[u8],
        owner_only: bool,
    ) -> Result<(), String> {
        self.require_cap("fs:write")?;
        self.deny_delegated_write(path)?;
        spark_cap_fs::fs_write_bytes(&self.broad_scope(), path, data, owner_only)
            .map_err(|err| err.to_string())
    }

    pub(super) fn sqlite_query(
        &self,
        db_path: &str,
        sql: &str,
        params_json: &str,
    ) -> Result<String, String> {
        self.require_cap("fs:read")?;
        let params = parse_params(params_json)?;
        let rows = spark_cap_fs::fs_sqlite_query(&self.fs_scope(), db_path, sql, &params, SQL_ROWS)
            .map_err(|err| err.to_string())?;
        serde_json::to_string(&rows).map_err(|err| err.to_string())
    }

    pub(super) fn ensure_scope_path(&self, path: &str) -> Result<(), String> {
        spark_cap_fs::fs_stat(&self.read_scope(), path)
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
}

fn same_path(path: &str, exact: &std::path::Path) -> bool {
    let requested = std::path::Path::new(path);
    let left = std::fs::canonicalize(requested)
        .ok()
        .or_else(|| std::path::absolute(requested).ok());
    let right = std::fs::canonicalize(exact)
        .ok()
        .or_else(|| std::path::absolute(exact).ok());
    match (left, right) {
        (Some(left), Some(right)) => left == right,
        _ => false,
    }
}

fn parse_params(params_json: &str) -> Result<Vec<String>, String> {
    let trimmed = params_json.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|err| format!("sqlite params: {err}"))?;
    let serde_json::Value::Array(items) = value else {
        return Err("sqlite params must be a JSON array".to_string());
    };
    Ok(items
        .into_iter()
        .map(|item| match item {
            serde_json::Value::String(text) => text,
            other => other.to_string(),
        })
        .collect())
}
