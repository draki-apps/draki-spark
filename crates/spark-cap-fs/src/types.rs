use std::path::PathBuf;

/// Host-declared filesystem capability for one plugin.
///
/// Supported `allowed_paths` scope tokens:
/// - `$ACTIVE_CONTEXT`: `active_dir` tree plus exact `active_files`
/// - `$CONFIG` and `$CONFIG/<rel>`: plugin configuration directory (credential files blocked unless named explicitly)
/// - `$CACHE` and `$CACHE/<rel>`: per-plugin cache directory
/// - `$MEDIA_CAPTURE`: process-scoped temporary screen capture directory
/// - `$DESKTOP` and `$DESKTOP/<rel>`: user desktop directory
/// - `$LOCALAPPDATA` and `$LOCALAPPDATA/<rel>`: host local data directory (`dirs::data_local_dir()`)
/// - `$APPDATA` and `$APPDATA/<rel>`: host roaming/application data directory (`dirs::data_dir()`)
/// - `~`, `~/`, and `~/<rel>`: user home directory
/// - Absolute filesystem paths
#[derive(Debug, Clone)]
pub struct FsScope {
    /// Scope tokens and absolute roots. See [`FsScope`].
    pub allowed_paths: Vec<String>,
    /// Files the user currently has open. Honored by `$ACTIVE_CONTEXT`.
    pub active_files: Vec<PathBuf>,
    /// Directory the user is working in. Honored by `$ACTIVE_CONTEXT`.
    pub active_dir: Option<PathBuf>,
    /// Plugin configuration directory. Honored by `$CONFIG` and `$CONFIG/<rel>`.
    pub config_dir: PathBuf,
    /// Per-plugin cache directory. Honored by `$CACHE`.
    pub cache_dir: PathBuf,
    /// Desktop directory. Honored by `$DESKTOP` when present.
    pub desktop_dir: Option<PathBuf>,
    /// Home directory. Honored by `~/...` when present.
    pub home_dir: Option<PathBuf>,
}

/// Metadata returned by [`crate::fs_stat`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FsStat {
    pub exists: bool,
    pub is_dir: bool,
    pub is_file: bool,
    pub size: u64,
    pub modified_ms: Option<i64>,
}

/// One directory entry returned by [`crate::fs_list_dir`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FsDirEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_file: bool,
    pub size: u64,
}
