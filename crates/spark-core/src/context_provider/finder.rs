#![cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{ActiveContext, FrontmostAppRef};

const SELECTION_MARK: &str = "---selection---";
const WINDOW_MARK: &str = "---window---";
const DESKTOP_MARK: &str = "---desktop---";

#[derive(Debug, Clone, PartialEq, Eq)]
struct FinderPaths {
    selection: Vec<PathBuf>,
    window: Option<PathBuf>,
    desktop: Option<PathBuf>,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(super) const FINDER_SCRIPT: &str = r#"set selectedPaths to ""
set windowPath to ""
set desktopPath to ""
try
  tell application id "com.apple.finder"
    try
      set theSelection to selection
      repeat with itemIndex from 1 to (count of theSelection)
        try
          set selectedPaths to selectedPaths & POSIX path of ((item itemIndex of theSelection) as alias) & linefeed
        end try
      end repeat
    end try
    try
      set windowPath to POSIX path of (target of front Finder window as alias)
    end try
  end tell
end try
try
  set desktopPath to POSIX path of (path to desktop folder)
end try
return "---selection---" & linefeed & selectedPaths & "---window---" & linefeed & windowPath & linefeed & "---desktop---" & linefeed & desktopPath"#;

pub(super) fn finder_context_from_output(
    stdout: &str,
    app: &FrontmostAppRef,
    exists: impl Fn(&Path) -> bool,
    is_dir: impl Fn(&Path) -> bool,
) -> Option<ActiveContext> {
    let parsed = parse_finder_output(stdout);
    let selected = dedup_paths(parsed.selection.into_iter().filter(|path| exists(path)));
    if let Some(first) = selected.first()
        && let Some(directory) = super::paths::parent_directory(first)
        && is_dir(&directory)
    {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(directory),
            selected,
        ));
    }
    if let Some(directory) = parsed.window.filter(|path| is_dir(path)) {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(directory),
            Vec::new(),
        ));
    }
    if let Some(directory) = parsed.desktop.filter(|path| is_dir(path)) {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(directory),
            Vec::new(),
        ));
    }
    None
}

fn parse_finder_output(stdout: &str) -> FinderPaths {
    let mut section = FinderSection::None;
    let mut selection = Vec::new();
    let mut window = None;
    let mut desktop = None;
    for raw_line in stdout.split(['\n', '\r']) {
        if raw_line.is_empty() {
            continue;
        }
        let trimmed = raw_line.trim();
        match trimmed {
            SELECTION_MARK => {
                section = FinderSection::Selection;
                continue;
            }
            WINDOW_MARK => {
                section = FinderSection::Window;
                continue;
            }
            DESKTOP_MARK => {
                section = FinderSection::Desktop;
                continue;
            }
            _ => {}
        }
        let Some(path) = absolute_path(trimmed) else {
            continue;
        };
        match section {
            FinderSection::Selection => selection.push(path),
            FinderSection::Window if window.is_none() => window = Some(path),
            FinderSection::Desktop if desktop.is_none() => desktop = Some(path),
            _ => {}
        }
    }
    FinderPaths {
        selection,
        window,
        desktop,
    }
}

#[derive(Clone, Copy)]
enum FinderSection {
    None,
    Selection,
    Window,
    Desktop,
}

fn absolute_path(line: &str) -> Option<PathBuf> {
    let trimmed = line.trim();
    if !trimmed.starts_with('/') || super::paths::str_has_control_chars(trimmed) {
        return None;
    }
    Some(super::paths::normalize_path(PathBuf::from(trimmed)))
}

fn dedup_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for path in paths {
        if seen.insert(path.clone()) {
            unique.push(path);
        }
    }
    unique
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::super::ActiveContext;
    use super::super::support::finder_app;
    use super::finder_context_from_output;

    fn finder_script(
        selection: &[PathBuf],
        window: Option<&Path>,
        desktop: Option<&Path>,
    ) -> String {
        let render = |path: &Path| path.to_string_lossy().replace('\\', "/");
        let mut output = String::from("---selection---\n");
        for path in selection {
            output.push_str(&render(path));
            output.push('\n');
        }
        output.push_str("---window---\n");
        if let Some(path) = window {
            output.push_str(&render(path));
            output.push('\n');
        }
        output.push_str("---desktop---\n");
        if let Some(path) = desktop {
            output.push_str(&render(path));
            output.push('\n');
        }
        output
    }

    #[test]
    fn finder_parser_covers_selection_window_and_desktop() {
        let docs = PathBuf::from("/var/tmp/spark-test/Docs");
        let projects = docs.join("Projects");
        let desktop = PathBuf::from("/var/tmp/spark-test/Desktop");
        let downloads = PathBuf::from("/var/tmp/spark-test/Downloads");
        let notes = docs.join("notes.txt");
        let first = docs.join("a.txt");
        let second = docs.join("b.txt");
        let broken = docs.join("broken-alias");
        let app = finder_app();
        let dirs = [
            docs.clone(),
            projects.clone(),
            desktop.clone(),
            downloads.clone(),
        ];
        let files = [notes.clone(), first.clone(), second.clone()];
        let exists = |path: &Path| {
            dirs.iter().any(|dir| dir == path) || files.iter().any(|file| file == path)
        };
        let is_dir = |path: &Path| dirs.iter().any(|dir| dir == path);

        let single = finder_context_from_output(
            &finder_script(std::slice::from_ref(&notes), Some(&docs), Some(&desktop)),
            &app,
            exists,
            is_dir,
        )
        .expect("single file");
        assert_eq!(single.active_dir.as_deref(), Some(docs.as_path()));
        assert_eq!(single.selected_files, vec![notes.clone()]);
        assert_eq!(single.primary_selected(), Some(notes.as_path()));
        assert_eq!(single.effective_dir().as_deref(), Some(docs.as_path()));
        assert!(!single.is_empty());
        assert_eq!(single.provider_id, "finder");
        assert_eq!(single.source_app, "Finder");
        assert_eq!(single.source_bundle_id, "com.apple.finder");

        let multiple = finder_context_from_output(
            &finder_script(
                &[first.clone(), second.clone(), first.clone()],
                Some(&docs),
                Some(&desktop),
            ),
            &app,
            exists,
            is_dir,
        )
        .expect("multiple files");
        assert_eq!(multiple.active_dir.as_deref(), Some(docs.as_path()));
        assert_eq!(multiple.selected_files, vec![first, second]);

        let folder = finder_context_from_output(
            &finder_script(
                std::slice::from_ref(&projects),
                Some(&projects),
                Some(&desktop),
            ),
            &app,
            exists,
            is_dir,
        )
        .expect("selected folder");
        assert_eq!(folder.active_dir.as_deref(), Some(docs.as_path()));
        assert_eq!(folder.selected_files, vec![projects]);
        assert_ne!(folder.active_dir.as_deref(), folder.primary_selected());

        let window = finder_context_from_output(
            &finder_script(&[], Some(&downloads), Some(&desktop)),
            &app,
            exists,
            is_dir,
        )
        .expect("window target");
        assert_eq!(window.active_dir.as_deref(), Some(downloads.as_path()));
        assert!(window.selected_files.is_empty());

        assert!(
            finder_context_from_output(
                "---selection---\nmissing value\n---window---\nmissing value\n---desktop---\n",
                &app,
                exists,
                is_dir,
            )
            .is_none()
        );
        let desktop_script = format!(
            "---selection---\n---window---\n---desktop---\n{}\n",
            desktop.to_string_lossy().replace('\\', "/")
        );
        let desktop_ctx = finder_context_from_output(&desktop_script, &app, exists, is_dir)
            .expect("desktop fallback");
        assert_eq!(desktop_ctx.active_dir.as_deref(), Some(desktop.as_path()));
        assert!(desktop_ctx.selected_files.is_empty());

        let broken_script = format!(
            "---selection---\nmissing value\n{broken}\n---window---\n{docs}\n---desktop---\n{desktop}\n",
            broken = broken.to_string_lossy().replace('\\', "/"),
            docs = docs.to_string_lossy().replace('\\', "/"),
            desktop = desktop.to_string_lossy().replace('\\', "/")
        );
        let recovered = finder_context_from_output(&broken_script, &app, exists, is_dir)
            .expect("broken alias falls back to the window");
        assert_eq!(recovered.active_dir.as_deref(), Some(docs.as_path()));
        assert!(recovered.selected_files.is_empty());

        let no_dir = ActiveContext {
            provider_id: "finder".to_string(),
            source_app: String::new(),
            source_bundle_id: String::new(),
            source_pid: None,
            active_dir: None,
            selected_files: vec![notes.clone()],
        };
        assert_eq!(no_dir.effective_dir().as_deref(), Some(docs.as_path()));
        assert!(!no_dir.is_empty());
        let empty = ActiveContext {
            selected_files: Vec::new(),
            active_dir: None,
            ..no_dir
        };
        assert!(empty.is_empty());
        assert_eq!(empty.effective_dir(), None);
    }

    #[test]
    fn finder_parser_handles_cjk_spaces_cr_endings_and_drops_control_chars() {
        let app = finder_app();
        let dir = PathBuf::from("/var/tmp/spark-test/设计 文档");
        let cjk_file = dir.join("发布 说明 v2.md");
        let raw = format!(
            "---selection---\r/var/tmp/spark-test/bad\x07bell.txt\r{cjk}\r\n---window---\r\n{dir}/\r---desktop---\r",
            cjk = cjk_file.to_string_lossy().replace('\\', "/"),
            dir = dir.to_string_lossy().replace('\\', "/"),
        );
        let ctx =
            finder_context_from_output(&raw, &app, |p| p == cjk_file || p == dir, |p| p == dir)
                .expect("cjk finder context");
        assert_eq!(ctx.active_dir.as_deref(), Some(dir.as_path()));
        assert_eq!(ctx.selected_files, vec![cjk_file]);
    }
}
