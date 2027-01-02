//! Capability-gated process execution for Spark plugins.
//!
//! Programs must be bare allowlisted command names. The host resolves them
//! against `extra_dirs` and `PATH` and never routes them through a shell
//! unless that shell itself is on the allowlist.

mod policy;
mod resolve;
mod run;

pub use policy::{ExecPolicy, ExecRequest};
pub use run::{ExecOutput, exec_command, spawn_detached};

pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
pub const MAX_TIMEOUT_MS: u64 = 60_000;
pub const DEFAULT_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;

#[cfg(test)]
mod fixture_tests;
#[cfg(test)]
mod tests;
