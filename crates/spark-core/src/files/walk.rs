#![allow(unused_imports)]
#[allow(unused_imports)]
use std::collections::VecDeque;
use std::future::poll_fn;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::Poll;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, ReadBuf};
use tokio_util::sync::CancellationToken;

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem, TriggerBadge, TriggerKind};
use crate::pinyin::{MatchClass, MatchMode};

#[allow(unused_imports)]
use super::*;

const WALK_CANDIDATE_POOL_CAP: usize = 512;
const MDFIND_CANDIDATE_POOL_MIN: usize = 128;

pub(super) fn walk_blocking(
    root: &Path,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    if query.is_empty() || limit == 0 || cancel.is_cancelled() {
        return Vec::new();
    }
    let pool_cap = limit
        .saturating_mul(16)
        .clamp(WALK_CANDIDATE_POOL_CAP, MAX_WALK_VISITS);
    let mut queue = std::collections::VecDeque::from([(root.to_path_buf(), 0_u8)]);
    let mut found = Vec::new();
    let mut exact_prefix_hits = 0_usize;
    let mut visited = 0_usize;
    while let Some((dir, depth)) = queue.pop_front() {
        if cancel.is_cancelled() || exact_prefix_hits >= pool_cap || visited >= MAX_WALK_VISITS {
            break;
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            visited += 1;
            #[cfg(test)]
            cancel_walk_if_testing(visited, cancel);
            if cancel.is_cancelled() || exact_prefix_hits >= pool_cap || visited > MAX_WALK_VISITS {
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let is_symlink = file_type.is_symlink();
            let is_dir = file_type.is_dir();
            if let Some(class) = crate::pinyin::match_name(&name, query, MatchMode::Search)
                && (found.len() < pool_cap || class < MatchClass::LiteralSubstring)
            {
                if class == MatchClass::ExactPrefix {
                    exact_prefix_hits += 1;
                }
                found.push(ScoredName {
                    class,
                    name: name.clone(),
                    path: path.clone(),
                    is_dir,
                });
            }
            if is_dir && !is_symlink && depth + 1 < MAX_WALK_DEPTH && should_descend(&name) {
                queue.push_back((path, depth + 1));
            }
        }
    }
    rank_scored(found, limit)
}

#[cfg(test)]
pub(super) fn cancel_walk_if_testing(visited: usize, cancel: &CancellationToken) {
    if visited < CANCEL_WALK_AFTER_VISITS.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    cancel.cancel();
}

pub(super) fn should_descend(name: &str) -> bool {
    !name.eq_ignore_ascii_case("node_modules")
        && !name.eq_ignore_ascii_case("target")
        && !name.eq_ignore_ascii_case(".git")
}

pub(super) async fn mdfind_search(
    home: &Path,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Option<Vec<SearchItem>> {
    if cancel.is_cancelled() {
        return Some(Vec::new());
    }
    let pool_limit = limit.saturating_mul(8).max(MDFIND_CANDIDATE_POOL_MIN);
    let mut child = spawn_mdfind(home, query)?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.start_kill();
        let _ = child.wait().await;
        return None;
    };
    let reader = tokio::spawn(async move { read_stdout_lines(stdout, pool_limit).await });
    let abort = reader.abort_handle();
    let joined = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            abort.abort();
            let _ = child.start_kill();
            let _ = child.wait().await;
            return Some(Vec::new());
        }
        joined = reader => joined,
    };
    let Ok(Ok(lines)) = joined else {
        let _ = child.start_kill();
        let _ = child.wait().await;
        return None;
    };
    let reached_limit = lines.len() >= pool_limit;
    if reached_limit {
        let _ = child.start_kill();
    }
    let status = child.wait().await.ok()?;
    if !reached_limit && !status.success() {
        return None;
    }
    Some(classify_paths(lines, query, limit, cancel).await)
}

pub(super) fn spawn_mdfind(home: &Path, query: &str) -> Option<tokio::process::Child> {
    tokio::process::Command::new("mdfind")
        .arg("-onlyin")
        .arg(home)
        .arg("-name")
        .arg(query)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()
}

pub(super) async fn read_stdout_lines(
    mut stdout: tokio::process::ChildStdout,
    limit: usize,
) -> std::io::Result<Vec<String>> {
    let mut pending = Vec::new();
    let mut lines = Vec::new();
    let mut storage = [0_u8; 8192];
    loop {
        if lines.len() >= limit {
            break;
        }
        let read = poll_fn(|cx| {
            let mut buffer = ReadBuf::new(&mut storage);
            match Pin::new(&mut stdout).poll_read(cx, &mut buffer) {
                Poll::Pending => Poll::Pending,
                Poll::Ready(Ok(())) => Poll::Ready(Ok(buffer.filled().len())),
                Poll::Ready(Err(err)) => Poll::Ready(Err(err)),
            }
        })
        .await?;
        if read == 0 {
            break;
        }
        pending.extend_from_slice(&storage[..read]);
        if drain_lines(&mut pending, &mut lines, limit) {
            break;
        }
    }
    if lines.len() < limit && !pending.is_empty() {
        if pending.last() == Some(&b'\r') {
            pending.pop();
        }
        if !pending.is_empty() {
            lines.push(String::from_utf8_lossy(&pending).into_owned());
        }
    }
    Ok(lines)
}

pub(super) fn drain_lines(pending: &mut Vec<u8>, lines: &mut Vec<String>, limit: usize) -> bool {
    while lines.len() < limit {
        let Some(pos) = pending.iter().position(|byte| *byte == b'\n') else {
            return false;
        };
        let mut line: Vec<u8> = pending.drain(..=pos).collect();
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        if line.is_empty() {
            continue;
        }
        lines.push(String::from_utf8_lossy(&line).into_owned());
    }
    true
}

pub(super) async fn classify_paths(
    paths: Vec<String>,
    query: &str,
    limit: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let cancel = cancel.clone();
    let query = query.to_string();
    tokio::task::spawn_blocking(move || {
        let mut found = Vec::new();
        for path in paths {
            if cancel.is_cancelled() {
                break;
            }
            let is_dir = Path::new(&path).is_dir();
            let name = Path::new(&path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            let class = crate::pinyin::match_name(&name, &query, MatchMode::Search).unwrap_or(
                if query.bytes().all(|byte| byte.is_ascii()) {
                    MatchClass::LiteralSubstring
                } else {
                    MatchClass::HanSubstring
                },
            );
            found.push(ScoredName {
                class,
                name,
                path: PathBuf::from(path),
                is_dir,
            });
        }
        rank_scored(found, limit)
    })
    .await
    .unwrap_or_default()
}

#[cfg(test)]
mod walk_pool_tests {
    use super::*;

    #[test]
    fn walk_blocking_does_not_drop_deeper_exact_matches_after_shallow_substrings() {
        let root = tempfile::tempdir().expect("tempdir");
        for idx in 0..24 {
            let shallow = root.path().join(format!("archive_{idx:02}_report_bak.txt"));
            std::fs::write(shallow, b"shallow").expect("write shallow");
        }
        let deep_dir = root.path().join("Documents").join("Quarterly");
        std::fs::create_dir_all(&deep_dir).expect("create deep dir");
        let exact = deep_dir.join("report.pdf");
        std::fs::write(&exact, b"exact").expect("write exact");

        let cancel = CancellationToken::new();
        let results = walk_blocking(root.path(), "report", 4, &cancel);
        assert_eq!(results.len(), 4);
        assert_eq!(results[0].title, "report.pdf");
        assert_eq!(
            results[0].path.as_deref(),
            Some(exact.to_string_lossy().as_ref())
        );
    }
}
