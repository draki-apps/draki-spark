//! Capability-gated filesystem access for Spark plugins.
//!
//! Every path is checked against the plugin scope before it is canonicalized.
//! Symlinks are followed only to prove they still land inside an allowed root.

mod io;
mod pathutil;
mod scope;
mod sqlite;
mod types;

pub use io::{
    fs_authorize_write, fs_list_dir, fs_read_bytes, fs_read_chunk, fs_stat, fs_write_bytes,
};
pub use sqlite::{MAX_SQLITE_SNAPSHOT_BYTES, fs_sqlite_query};
pub use types::{FsDirEntry, FsScope, FsStat};

/// Hard ceiling for [`fs_read_bytes`].
pub const MAX_READ_BYTES: usize = 32 * 1024 * 1024;
/// Hard ceiling for one [`fs_read_chunk`] call.
pub const MAX_CHUNK_BYTES: usize = 4 * 1024 * 1024;

pub fn to_json<T: serde::Serialize>(value: &T) -> anyhow::Result<String> {
    Ok(serde_json::to_string(value)?)
}

#[cfg(test)]
mod tests;
