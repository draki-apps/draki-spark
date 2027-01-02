#![allow(unused_imports)]
use std::ffi::OsString;

use std::fs;

use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::process::Command;

use super::*;

use crate::model::ItemAction;

pub(super) fn touch(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

#[cfg(unix)]
pub(super) fn assert_zip(path: &Path) {
    let bytes = fs::read(path).unwrap();
    assert!(bytes.len() > 4, "{}", path.display());
    assert_eq!(&bytes[..2], b"PK");
}

#[cfg(unix)]
pub(super) fn zip_tools_ready() -> bool {
    Path::new("/usr/bin/unzip").is_file() && Path::new("/usr/bin/zip").is_file()
}

#[cfg(unix)]
pub(super) fn unzip_list(path: &Path) -> String {
    let output = Command::new("/usr/bin/unzip")
        .arg("-l")
        .arg(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[cfg(unix)]
pub(super) fn unzip_entry(path: &Path, name: &str) -> Vec<u8> {
    let output = Command::new("/usr/bin/unzip")
        .arg("-p")
        .arg(path)
        .arg(name)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

pub(super) fn count_of(change: BufferChange) -> usize {
    match change {
        BufferChange::Added(count)
        | BufferChange::AlreadyPresent(count)
        | BufferChange::Full(count) => count,
    }
}

pub(super) fn payload_of(item: &SearchItem) -> &str {
    match &item.primary_action {
        ItemAction::ExecutePlugin { payload, .. } => payload,
        other => panic!("expected plugin action, got {other:?}"),
    }
}
