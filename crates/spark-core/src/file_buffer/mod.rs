//! Alfred-style file buffer: an ordered, de-duplicated path queue and safe batch actions.
//!
//! Paths are normalized (tilde expansion, absolute form, collapsed `.` / `..`) and de-duplicated
//! without losing insertion order. Batch actions never go through a shell and never silently
//! overwrite an existing file.

#![allow(unused_imports)]
use std::collections::HashSet;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
use std::ffi::{CString, c_char};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::files::shorten_home_path;
use crate::model::{ItemAction, ItemKind, SearchItem};

mod archive;
mod batch;
mod model;
mod path_norm;
mod platform;
mod platform_cmd;
#[cfg(test)]
mod tests_1;
#[cfg(test)]
mod tests_2;
#[cfg(test)]
mod tests_3;
#[cfg(test)]
mod tests_4;
#[cfg(test)]
mod tests_hardening;
#[cfg(test)]
mod tests_support;
mod transfer;

pub use batch::execute_batch_action;
pub use batch::parse_batch_action;
pub use model::BatchAction;
pub use model::BatchOutcome;
pub use model::BufferChange;
pub use model::BufferToggle;
pub use model::FILE_BUFFER_PLUGIN_ID;
pub use model::FileBuffer;
pub use model::MAX_BUFFERED_FILES;

use archive::*;
use batch::*;
#[allow(unused_imports)]
use model::*;
use path_norm::*;
use platform::*;
use platform_cmd::*;
use transfer::*;
