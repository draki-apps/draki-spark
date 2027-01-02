use std::path::{Path, PathBuf};

use super::{ActiveContext, ContextProvider, FrontmostAppRef};

const MAX_WORKSPACE_WALK: usize = 6;
const WORKSPACE_MARKERS: [&str; 3] = [".git", "Cargo.toml", "package.json"];

pub(super) fn str_has_control_chars(text: &str) -> bool {
    text.chars().any(char::is_control)
}

pub(super) fn path_has_control_chars(path: &Path) -> bool {
    path.to_string_lossy().chars().any(char::is_control)
}

pub(super) fn make_context(
    provider_id: &str,
    app: &FrontmostAppRef,
    active_dir: Option<PathBuf>,
    selected_files: Vec<PathBuf>,
) -> ActiveContext {
    ActiveContext {
        provider_id: provider_id.to_string(),
        source_app: app.name.clone().unwrap_or_default(),
        source_bundle_id: app.bundle_id.clone().unwrap_or_default(),
        source_pid: app.pid,
        active_dir,
        selected_files,
    }
}

pub(super) fn probe_ax_document(
    provider: &dyn ContextProvider,
    app: &FrontmostAppRef,
) -> Option<ActiveContext> {
    if !provider.matches(app) {
        return None;
    }
    let pid = app.pid.filter(|pid| *pid > 0)?;
    let raw = super::platform::read_focused_ax_document(pid)?;
    context_from_document_url(provider.id(), app, &raw)
}

fn context_from_document_url(
    provider_id: &str,
    app: &FrontmostAppRef,
    raw: &str,
) -> Option<ActiveContext> {
    let path = parse_file_url(raw)?;
    context_from_document(provider_id, app, &path)
}

fn context_from_document(
    provider_id: &str,
    app: &FrontmostAppRef,
    document: &Path,
) -> Option<ActiveContext> {
    if path_has_control_chars(document) {
        return None;
    }
    if document.is_dir() {
        return Some(make_context(
            provider_id,
            app,
            Some(document.to_path_buf()),
            Vec::new(),
        ));
    }
    if !document.is_file() {
        return None;
    }
    Some(make_context(
        provider_id,
        app,
        nearest_workspace_root(document),
        vec![document.to_path_buf()],
    ))
}

/// Percent-decodes a `file://` URL. Absolute POSIX paths are accepted too, because
/// a few AppKit hosts put a raw path in `AXDocument`. Rejects decoded control bytes.
fn parse_file_url(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || str_has_control_chars(trimmed) {
        return None;
    }
    if let Ok(url) = url::Url::parse(trimmed) {
        if url.scheme() != "file" {
            return None;
        }
        let path = url.to_file_path().ok().map(normalize_path)?;
        return (!path_has_control_chars(&path)).then_some(path);
    }
    if trimmed.starts_with('/') {
        let path = normalize_path(PathBuf::from(trimmed));
        return (!path_has_control_chars(&path)).then_some(path);
    }
    None
}

pub(super) fn normalize_path(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if text.len() > 1 && text.ends_with('/') {
        let stripped = text.trim_end_matches('/');
        if stripped.is_empty() {
            return PathBuf::from("/");
        }
        return PathBuf::from(stripped);
    }
    path
}

/// Walks at most six ancestors looking for `.git`, `Cargo.toml`, or `package.json`.
/// Falls back to the file's parent (or the directory itself when `path` is a directory).
fn nearest_workspace_root(path: &Path) -> Option<PathBuf> {
    let start = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()?.to_path_buf()
    };
    let mut current = start.clone();
    for _ in 0..MAX_WORKSPACE_WALK {
        if has_workspace_marker(&current) {
            return Some(current);
        }
        if !current.pop() {
            break;
        }
    }
    Some(start)
}

fn has_workspace_marker(dir: &Path) -> bool {
    WORKSPACE_MARKERS
        .iter()
        .any(|marker| dir.join(marker).exists())
}

pub(super) fn parent_directory(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    if parent.as_os_str().is_empty() {
        return Some(PathBuf::from("/"));
    }
    Some(parent.to_path_buf())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::super::provider::{EDITOR_ID, FILE_MANAGER_ID};
    use super::super::support::{TempTree, app_ref};
    use super::{context_from_document, nearest_workspace_root, normalize_path, parse_file_url};

    #[test]
    fn parses_percent_encoded_file_urls_and_rejects_control_chars() {
        #[cfg(unix)]
        {
            let spaced = PathBuf::from("/var/tmp/workspace/My Documents/notes.txt");
            assert_eq!(
                parse_file_url("file:///var/tmp/workspace/My%20Documents/notes.txt")
                    .expect("space"),
                spaced
            );
            let chinese = PathBuf::from("/var/tmp/workspace/文档/说明.txt");
            assert_eq!(
                parse_file_url(
                    "file:///var/tmp/workspace/%E6%96%87%E6%A1%A3/%E8%AF%B4%E6%98%8E.txt"
                )
                .expect("chinese"),
                chinese
            );
            let round_trip = url::Url::from_file_path(&chinese).expect("url");
            assert!(round_trip.as_str().contains('%'));
            assert_eq!(
                parse_file_url(round_trip.as_str()).expect("round trip"),
                chinese
            );
            assert!(parse_file_url("file:///var/tmp/bad%00nul.txt").is_none());
            assert!(parse_file_url("file:///var/tmp/bad%0Aline.txt").is_none());
            assert!(parse_file_url("/var/tmp/bad\x1bescape.txt").is_none());
        }
        #[cfg(windows)]
        {
            let spaced = PathBuf::from(r"C:\Work\My Documents\notes.txt");
            assert_eq!(
                parse_file_url("file:///C:/Work/My%20Documents/notes.txt").expect("space"),
                spaced
            );
            let chinese = PathBuf::from(r"C:\Work\文档\说明.txt");
            assert_eq!(
                parse_file_url("file:///C:/Work/%E6%96%87%E6%A1%A3/%E8%AF%B4%E6%98%8E.txt")
                    .expect("chinese"),
                chinese
            );
            let round_trip = url::Url::from_file_path(&chinese).expect("url");
            assert!(round_trip.as_str().contains('%'));
            assert_eq!(
                parse_file_url(round_trip.as_str()).expect("round trip"),
                chinese
            );
            assert!(parse_file_url("file:///C:/Work/bad%00nul.txt").is_none());
            assert!(parse_file_url("file:///C:/Work/bad%1Besc.txt").is_none());
        }
        assert_eq!(normalize_path(PathBuf::from("///")), PathBuf::from("/"));
        assert!(parse_file_url("https://example.com/%E6%96%87%E6%A1%A3").is_none());
        assert!(parse_file_url("").is_none());
    }

    #[test]
    fn workspace_root_finds_git_dir_or_worktree_ancestor_including_cjk_paths() {
        let root = TempTree::new("git");
        let cjk_sub = root.path().join("模块 源码");
        fs::create_dir_all(&cjk_sub).expect("create cjk dir");
        fs::write(root.path().join(".git"), b"gitdir: nested\n").expect("write gitfile");
        let file = cjk_sub.join("主程序.rs");
        fs::write(&file, b"fn main() {}\n").expect("write main");
        assert_eq!(
            nearest_workspace_root(&file).expect("git root"),
            root.path()
        );

        let git_dir_repo = TempTree::new("gitdir");
        fs::create_dir_all(git_dir_repo.path().join(".git/refs")).expect("create .git dir");
        fs::create_dir_all(git_dir_repo.path().join("crates/core")).expect("create crate");
        let nested_rs = git_dir_repo.path().join("crates/core/lib.rs");
        fs::write(&nested_rs, b"").expect("write lib");
        assert_eq!(
            nearest_workspace_root(&nested_rs).expect("git dir root"),
            git_dir_repo.path()
        );

        let cargo = TempTree::new("cargo");
        fs::create_dir_all(cargo.path().join("src")).expect("cargo src");
        fs::write(cargo.path().join("Cargo.toml"), b"[package]\n").expect("Cargo.toml");
        let lib = cargo.path().join("src/lib.rs");
        fs::write(&lib, b"").expect("lib.rs");
        assert_eq!(
            nearest_workspace_root(&lib).expect("cargo root"),
            cargo.path()
        );

        let loose = TempTree::new("loose");
        let note = loose.path().join("note.txt");
        fs::write(&note, b"n").expect("note");
        assert_eq!(
            nearest_workspace_root(&note).expect("loose parent"),
            loose.path()
        );

        let deep = TempTree::new("deep");
        fs::write(deep.path().join(".git"), b"x").expect("deep git");
        let mut within = deep.path().to_path_buf();
        for name in ["l1", "l2", "l3", "l4", "l5"] {
            within.push(name);
        }
        fs::create_dir_all(&within).expect("within");
        let near = within.join("main.rs");
        fs::write(&near, b"x").expect("near");
        assert_eq!(
            nearest_workspace_root(&near).expect("within 6"),
            deep.path()
        );

        let mut too_far = within;
        too_far.push("l6");
        fs::create_dir_all(&too_far).expect("too_far");
        let far = too_far.join("main.rs");
        fs::write(&far, b"x").expect("far");
        assert_eq!(
            nearest_workspace_root(&far).expect("fallback parent"),
            too_far
        );
    }

    #[test]
    fn document_path_sets_selection_or_directory() {
        let root = TempTree::new("doc");
        fs::write(root.path().join("package.json"), b"{}\n").expect("package.json");
        let nested = root.path().join("src");
        fs::create_dir_all(&nested).expect("nested");
        let file = nested.join("main.ts");
        fs::write(&file, b"export {}\n").expect("main.ts");
        let app = app_ref(Some("com.microsoft.VSCode"), Some("Code"));
        let file_ctx = context_from_document(EDITOR_ID, &app, &file).expect("file ctx");
        assert_eq!(file_ctx.selected_files, vec![file]);
        assert_eq!(file_ctx.active_dir.as_deref(), Some(root.path()));
        let dir_ctx = context_from_document(FILE_MANAGER_ID, &app, root.path()).expect("dir ctx");
        assert_eq!(dir_ctx.active_dir.as_deref(), Some(root.path()));
        assert!(dir_ctx.selected_files.is_empty());
        assert_eq!(dir_ctx.provider_id, FILE_MANAGER_ID);
    }
}
