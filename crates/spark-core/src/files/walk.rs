use std::collections::{HashSet, VecDeque};
use std::future::poll_fn;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::Poll;

use tokio::io::{AsyncRead, ReadBuf};
use tokio_util::sync::CancellationToken;

use crate::model::SearchItem;
use crate::pinyin::{MatchClass, MatchMode};

#[cfg(test)]
use super::CANCEL_WALK_AFTER_VISITS;
#[cfg(not(unix))]
use super::normalize_lexical;
use super::{MAX_WALK_DEPTH, MAX_WALK_VISITS, ScoredName, rank_scored};

const WALK_CANDIDATE_POOL_CAP: usize = 512;
const MDFIND_CANDIDATE_POOL_MIN: usize = 128;
const MDFIND_CANDIDATE_POOL_MAX: usize = 2_048;
const MAX_MDFIND_LINE_BYTES: usize = 16 * 1024;

/// Detects directory traversal loops caused by symlinks, junctions, bind mounts, or firmlinks.
#[derive(Default)]
pub(super) struct VisitedDirs {
    #[cfg(unix)]
    seen: HashSet<(u64, u64)>,
    #[cfg(not(unix))]
    seen: HashSet<PathBuf>,
}

impl VisitedDirs {
    pub(super) fn enter(&mut self, dir: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let Ok(meta) = std::fs::metadata(dir) else {
                return false;
            };
            if !meta.is_dir() {
                return false;
            }
            self.seen.insert((meta.dev(), meta.ino()))
        }
        #[cfg(not(unix))]
        {
            let Ok(meta) = std::fs::metadata(dir) else {
                return false;
            };
            if !meta.is_dir() {
                return false;
            }
            let key = std::fs::canonicalize(dir).unwrap_or_else(|_| normalize_lexical(dir));
            self.seen.insert(key)
        }
    }
}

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
    let mut visited_dirs = VisitedDirs::default();
    let mut queue = VecDeque::from([(root.to_path_buf(), 0_u8)]);
    let mut found = Vec::new();
    let mut exact_prefix_hits = 0_usize;
    let mut visited = 0_usize;
    while let Some((dir, depth)) = queue.pop_front() {
        if cancel.is_cancelled() || exact_prefix_hits >= pool_cap || visited >= MAX_WALK_VISITS {
            break;
        }
        if !visited_dirs.enter(&dir) {
            continue;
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
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let is_symlink = file_type.is_symlink();
            let is_dir = file_type.is_dir();
            let raw_name = entry.file_name();
            let name_cow = raw_name.to_string_lossy();
            if name_cow == "." || name_cow == ".." {
                continue;
            }
            let descend =
                is_dir && !is_symlink && depth + 1 < MAX_WALK_DEPTH && should_descend(&name_cow);
            let matched = crate::pinyin::match_name(&name_cow, query, MatchMode::Search);
            if matched.is_none() && !descend {
                continue;
            }
            let path = entry.path();
            if let Some(class) = matched
                && (found.len() < pool_cap || class < MatchClass::LiteralSubstring)
            {
                if class == MatchClass::ExactPrefix {
                    exact_prefix_hits += 1;
                }
                found.push(ScoredName {
                    class,
                    name: name_cow.into_owned(),
                    path: path.clone(),
                    is_dir,
                });
            }
            if descend {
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
    let pool_limit = limit
        .saturating_mul(8)
        .clamp(MDFIND_CANDIDATE_POOL_MIN, MDFIND_CANDIDATE_POOL_MAX);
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
    let mut discarding_oversized = false;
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
        let mut chunk = &storage[..read];
        if discarding_oversized {
            if let Some(pos) = chunk.iter().position(|byte| *byte == b'\n') {
                chunk = &chunk[pos + 1..];
                discarding_oversized = false;
            } else {
                continue;
            }
        }
        pending.extend_from_slice(chunk);
        if drain_lines(&mut pending, &mut lines, limit) {
            break;
        }
        if pending.len() > MAX_MDFIND_LINE_BYTES {
            pending.clear();
            discarding_oversized = true;
        }
    }
    if !discarding_oversized
        && lines.len() < limit
        && !pending.is_empty()
        && pending.len() <= MAX_MDFIND_LINE_BYTES
    {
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
        if line.is_empty() || line.len() > MAX_MDFIND_LINE_BYTES {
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
    let query_is_ascii = query.is_ascii();
    tokio::task::spawn_blocking(move || {
        let mut found = Vec::with_capacity(paths.len());
        for path in paths {
            if cancel.is_cancelled() {
                break;
            }
            let path_ref = Path::new(&path);
            let is_dir = path_ref.is_dir();
            let name = path_ref
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone());
            let class = crate::pinyin::match_name(&name, &query, MatchMode::Search).unwrap_or(
                if query_is_ascii {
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
        let _guard = crate::files::tests_support::cache_test_lock();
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
