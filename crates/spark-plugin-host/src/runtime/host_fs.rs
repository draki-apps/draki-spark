use std::path::{Path, PathBuf};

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

    pub(super) fn broad_scope(&self) -> FsScope {
        let context = lock(&self.host.active_context).clone();
        let config = lock(&self.host.config_dir).clone();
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

    pub(super) fn deny_delegated_write(&self, path: &str) -> Result<(), String> {
        let Some(exact) = &self.call_ctx.delegated_read_path else {
            return Ok(());
        };
        if same_path(path, exact) {
            return Err("writes to the delegated file are forbidden".to_string());
        }
        Ok(())
    }

    pub(super) fn ensure_write_path(&self, path: &str) -> Result<PathBuf, String> {
        self.require_cap("fs:write")?;
        self.deny_delegated_write(path)?;
        let scope = self.broad_scope();
        let owned = path.to_owned();
        run_fs_blocking(move || {
            spark_cap_fs::fs_authorize_write(&scope, &owned).map_err(|err| err.to_string())
        })
    }

    pub(super) fn stat_path(&self, path: &str) -> Result<WitStat, String> {
        self.require_cap("fs:read")?;
        let scope = self.fs_scope();
        let owned = path.to_owned();
        let stat = run_fs_blocking(move || {
            spark_cap_fs::fs_stat(&scope, &owned).map_err(|err| err.to_string())
        })?;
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
        let scope = self.fs_scope();
        let owned = path.to_owned();
        let entries = run_fs_blocking(move || {
            spark_cap_fs::fs_list_dir(&scope, &owned, LIST_CAP).map_err(|err| err.to_string())
        })?;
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
        let scope = self.fs_scope();
        let owned = path.to_owned();
        run_fs_blocking(move || {
            spark_cap_fs::fs_read_bytes(&scope, &owned, MAX_READ_BYTES)
                .map_err(|err| err.to_string())
        })
    }

    pub(super) fn read_chunk(&self, path: &str, offset: u64, len: u32) -> Result<Vec<u8>, String> {
        self.require_cap("fs:read")?;
        let len = usize::try_from(len).unwrap_or(MAX_CHUNK_BYTES);
        let scope = self.fs_scope();
        let owned = path.to_owned();
        run_fs_blocking(move || {
            spark_cap_fs::fs_read_chunk(&scope, &owned, offset, len).map_err(|err| err.to_string())
        })
    }

    pub(super) fn write_bytes(
        &self,
        path: &str,
        data: &[u8],
        owner_only: bool,
    ) -> Result<(), String> {
        self.require_cap("fs:write")?;
        self.deny_delegated_write(path)?;
        let scope = self.broad_scope();
        let owned_path = path.to_owned();
        let owned_data = data.to_vec();
        run_fs_blocking(move || {
            spark_cap_fs::fs_write_bytes(&scope, &owned_path, &owned_data, owner_only)
                .map_err(|err| err.to_string())
        })
    }

    pub(super) fn sqlite_query(
        &self,
        db_path: &str,
        sql: &str,
        params_json: &str,
    ) -> Result<String, String> {
        self.require_cap("fs:read")?;
        let params = parse_params(params_json)?;
        let scope = self.fs_scope();
        let owned_db = db_path.to_owned();
        let owned_sql = sql.to_owned();
        let rows = run_fs_blocking(move || {
            spark_cap_fs::fs_sqlite_query(&scope, &owned_db, &owned_sql, &params, SQL_ROWS)
                .map_err(|err| err.to_string())
        })?;
        serde_json::to_string(&rows).map_err(|err| err.to_string())
    }

    pub(super) fn ensure_scope_path(&self, path: &str) -> Result<(), String> {
        let scope = self.read_scope();
        let owned = path.to_owned();
        run_fs_blocking(move || {
            spark_cap_fs::fs_stat(&scope, &owned)
                .map(|_| ())
                .map_err(|err| err.to_string())
        })
    }
}

fn run_fs_blocking<T, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| {
                handle
                    .block_on(tokio::task::spawn_blocking(work))
                    .map_err(|err| format!("blocking fs task failed: {err}"))?
            })
        }
        _ => work(),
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

#[cfg(test)]
mod tests {
    use super::run_fs_blocking;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn run_fs_blocking_offloads_to_spawn_blocking_pool() {
        let caller_thread = std::thread::current().id();
        let worker_thread =
            run_fs_blocking(|| Ok(std::thread::current().id())).expect("blocking call succeeds");
        assert_ne!(caller_thread, worker_thread);
    }
}
