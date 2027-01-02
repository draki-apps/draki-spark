use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::model::{ItemAction, ItemKind, SearchItem};
use crate::pinyin::MatchClass;

use super::{
    is_windows_drive_path, is_windows_unc_path, path_actions, path_matches_pin,
    retain_limit_with_pin, shorten_home_path,
};

pub(super) struct ScoredName {
    pub(super) class: MatchClass,
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) is_dir: bool,
}

/// Zero-allocation case-insensitive filename ordering for ASCII and Unicode names.
pub(super) fn cmp_ignore_case(left: &str, right: &str) -> Ordering {
    if left.is_ascii() && right.is_ascii() {
        for (&lb, &rb) in left.as_bytes().iter().zip(right.as_bytes()) {
            match lb.to_ascii_lowercase().cmp(&rb.to_ascii_lowercase()) {
                Ordering::Equal => {}
                non_eq => return non_eq,
            }
        }
        return left.len().cmp(&right.len());
    }
    left.chars()
        .flat_map(char::to_lowercase)
        .cmp(right.chars().flat_map(char::to_lowercase))
}

pub(super) fn sort_scored(found: &mut [ScoredName]) {
    found.sort_by(|left, right| {
        left.class.cmp(&right.class).then_with(|| {
            right.is_dir.cmp(&left.is_dir).then_with(|| {
                cmp_ignore_case(&left.name, &right.name)
                    .then_with(|| left.name.cmp(&right.name))
                    .then_with(|| left.path.cmp(&right.path))
            })
        })
    });
}

pub(super) fn rank_scored(found: Vec<ScoredName>, limit: usize) -> Vec<SearchItem> {
    rank_scored_with_pin(found, limit, &[])
}

pub(super) fn rank_scored_with_pin(
    mut found: Vec<ScoredName>,
    limit: usize,
    pin_keys: &[PathBuf],
) -> Vec<SearchItem> {
    sort_scored(&mut found);
    retain_limit_with_pin(&mut found, limit, |item| {
        path_matches_pin(&item.path, pin_keys)
    });
    score_scored(found)
}

pub(super) fn score_scored(found: Vec<ScoredName>) -> Vec<SearchItem> {
    found
        .into_iter()
        .enumerate()
        .map(|(index, item)| {
            let penalty = i64::try_from(index).unwrap_or(i64::MAX).min(699);
            let score = item.class.base() - penalty;
            let abs = item.path.to_string_lossy();
            file_item(&item.name, &abs, item.is_dir, score)
        })
        .collect()
}

pub(super) fn score_paths(found: Vec<(String, PathBuf, bool)>) -> Vec<SearchItem> {
    let total = i64::try_from(found.len()).unwrap_or(i64::MAX);
    found
        .into_iter()
        .enumerate()
        .map(|(index, (name, path, is_dir))| {
            let abs = path.to_string_lossy();
            let score = total - i64::try_from(index).unwrap_or(0);
            file_item(&name, &abs, is_dir, score)
        })
        .collect()
}

pub(super) fn app_bundle_target(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let lower = normalized.to_ascii_lowercase();
    if lower.ends_with(".app") {
        return Some(path.to_string());
    }
    let marker = ".app/contents/macos/";
    let idx = lower.find(marker)?;
    path.get(..idx.saturating_add(".app".len()))
        .map(str::to_owned)
}

pub(super) fn app_bundle_item(bundle: &str, score: i64) -> SearchItem {
    let title = crate::apps::bundle_display_name(Path::new(bundle)).unwrap_or_else(|| {
        Path::new(bundle)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| bundle.to_string())
    });
    let shortened = shorten_home_path(bundle);
    SearchItem {
        id: format!("app:{bundle}"),
        title,
        subtitle: shortened.clone(),
        kind: ItemKind::Application,
        icon_key: "app".to_string(),
        path: Some(bundle.to_string()),
        preview_text: None,
        badge: None,
        autocomplete: Some(shortened),
        score,
        primary_action: ItemAction::OpenPath {
            path: bundle.to_string(),
        },
        secondary_actions: path_actions(bundle),
        control: None,
    }
}

pub(super) fn file_item(name: &str, abs_path: &str, is_dir: bool, score: i64) -> SearchItem {
    if let Some(bundle) = app_bundle_target(abs_path) {
        return app_bundle_item(&bundle, score);
    }
    let shortened = shorten_home_path(abs_path);
    let autocomplete = if is_dir {
        Some(directory_autocomplete(&shortened))
    } else {
        Some(shortened.clone())
    };
    SearchItem {
        id: format!("{}:{abs_path}", if is_dir { "dir" } else { "file" }),
        title: name.to_string(),
        subtitle: shortened,
        kind: if is_dir {
            ItemKind::Directory
        } else {
            ItemKind::File
        },
        icon_key: if is_dir { "folder" } else { "file" }.to_string(),
        path: Some(abs_path.to_string()),
        preview_text: None,
        badge: None,
        autocomplete,
        score,
        primary_action: ItemAction::OpenPath {
            path: abs_path.to_string(),
        },
        secondary_actions: path_actions(abs_path),
        control: None,
    }
}

pub(super) fn directory_autocomplete(shortened: &str) -> String {
    if is_windows_unc_path(shortened) {
        let normalized = shortened.replace('/', "\\");
        return if normalized.ends_with('\\') {
            normalized
        } else {
            format!("{normalized}\\")
        };
    }
    let normalized = if is_windows_drive_path(shortened) {
        shortened.replace('\\', "/")
    } else {
        shortened.to_string()
    };
    if normalized == "~" {
        "~/".to_string()
    } else if normalized.ends_with('/') {
        normalized
    } else {
        format!("{normalized}/")
    }
}
