//! Finder front-window directory and selection, parsed from a short AppleScript.
//!
//! The script prints three lines so the decision stays unit-testable without Finder:
//! selection POSIX path, front-window target, then the desktop folder. A selected
//! folder stays in its parent and is highlighted; it is not opened. Missing windows,
//! bad aliases, a non-zero `osascript` status, and a 300ms timeout all fall through
//! to an ordinary empty summon.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Directory Spark should browse, plus the optional child to highlight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinderLocation {
    pub directory: PathBuf,
    pub select_path: Option<PathBuf>,
}

const FINDER_SCRIPT: &str = r#"set selectedPath to ""
set windowPath to ""
set desktopPath to ""
try
  tell application "Finder"
    try
      set theSelection to selection
      if (count of theSelection) > 0 then
        set selectedPath to POSIX path of (item 1 of theSelection as alias)
      end if
    end try
    try
      set windowPath to POSIX path of (target of front Finder window as alias)
    end try
  end tell
end try
try
  set desktopPath to POSIX path of (path to desktop folder)
end try
return selectedPath & linefeed & windowPath & linefeed & desktopPath"#;

/// Runs the Finder probe. Automation denial, timeout, and an unusable directory
/// resolve to `None` so the launcher can open on the empty state with no dialog.
pub async fn query_finder_selection() -> Option<FinderLocation> {
    let output = tokio::time::timeout(Duration::from_millis(300), run_osascript()).await;
    let output = match output {
        Ok(Ok(output)) if output.status.success() => output,
        _ => return None,
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let location = finder_location_from_output(true, &stdout)?;
    accept_finder_location(location)
}

async fn run_osascript() -> std::io::Result<std::process::Output> {
    #[cfg(target_os = "macos")]
    {
        tokio::process::Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(FINDER_SCRIPT)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "finder selection is only probed on macOS",
        ))
    }
}

/// Turns script stdout into a location. A non-zero exit, empty output, or a bad
/// alias with no usable window or desktop falls back to `None`.
pub fn finder_location_from_output(success: bool, stdout: &str) -> Option<FinderLocation> {
    if !success {
        return None;
    }
    parse_finder_output(stdout)
}

/// Parses the three-line probe. Selection wins over the window, and a selected
/// folder contributes its parent so browsing does not enter that folder.
pub fn parse_finder_output(stdout: &str) -> Option<FinderLocation> {
    let normalized = stdout.replace("\r\n", "\n").replace("\r", "\n");
    let mut lines = normalized.split('\n');
    let selection = lines.next().and_then(absolute_path);
    let window = lines.next().and_then(absolute_path);
    let desktop = lines.next().and_then(absolute_path);

    if let Some(selected) = selection
        && let Some(directory) = parent_directory(&selected)
    {
        return Some(FinderLocation {
            directory,
            select_path: Some(selected),
        });
    }
    if let Some(directory) = window.or(desktop) {
        return Some(FinderLocation {
            directory,
            select_path: None,
        });
    }
    None
}

/// Drops the location when the directory is not a real folder. A missing selection
/// still browses the directory.
pub fn accept_finder_location(mut location: FinderLocation) -> Option<FinderLocation> {
    if !location.directory.is_dir() {
        return None;
    }
    if location
        .select_path
        .as_ref()
        .is_some_and(|path| !path.exists())
    {
        location.select_path = None;
    }
    Some(location)
}

fn absolute_path(line: &str) -> Option<PathBuf> {
    let trimmed = line.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    if trimmed == "/" {
        return Some(PathBuf::from("/"));
    }
    Some(PathBuf::from(trimmed.trim_end_matches('/')))
}

fn parent_directory(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    if parent.as_os_str().is_empty() {
        return Some(PathBuf::from("/"));
    }
    Some(parent.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_file_browses_its_parent_and_keeps_the_file() {
        let location =
            parse_finder_output("/Users/me/Docs/notes.txt\n/Users/me/Docs\n/Users/me/Desktop\n")
                .expect("file selection");
        assert_eq!(location.directory, PathBuf::from("/Users/me/Docs"));
        assert_eq!(
            location.select_path,
            Some(PathBuf::from("/Users/me/Docs/notes.txt"))
        );
    }

    #[test]
    fn selected_folder_stays_in_the_parent_instead_of_entering_it() {
        let location = parse_finder_output(
            "/Users/me/Docs/Projects/\n/Users/me/Docs/Projects\n/Users/me/Desktop\n",
        )
        .expect("folder selection");
        assert_eq!(location.directory, PathBuf::from("/Users/me/Docs"));
        assert_eq!(
            location.select_path,
            Some(PathBuf::from("/Users/me/Docs/Projects"))
        );
    }

    #[test]
    fn no_selection_uses_the_front_window_directory() {
        let location =
            parse_finder_output("\n/Users/me/Downloads/\n/Users/me/Desktop\n").expect("window");
        assert_eq!(location.directory, PathBuf::from("/Users/me/Downloads"));
        assert_eq!(location.select_path, None);
    }

    #[test]
    fn desktop_is_used_when_there_is_no_window() {
        let location = parse_finder_output("\n\n/Users/me/Desktop/\n").expect("desktop");
        assert_eq!(location.directory, PathBuf::from("/Users/me/Desktop"));
        assert_eq!(location.select_path, None);

        let front_desktop = parse_finder_output("\n/Users/me/Desktop\n/Users/me/Desktop\n")
            .expect("desktop window");
        assert_eq!(front_desktop.directory, PathBuf::from("/Users/me/Desktop"));
        assert_eq!(front_desktop.select_path, None);
    }

    #[test]
    fn bad_alias_and_empty_output_fall_back() {
        assert_eq!(
            finder_location_from_output(false, "/Users/me/Docs/notes.txt\n/Users/me/Docs\n"),
            None
        );
        assert_eq!(parse_finder_output(""), None);
        assert_eq!(parse_finder_output("\n\n\n"), None);
        assert_eq!(
            parse_finder_output("missing value\nmissing value\n\n"),
            None
        );
        assert_eq!(parse_finder_output("not-a-path\n\n\n"), None);

        let recovered = parse_finder_output("missing value\n\n/Users/me/Desktop\n")
            .expect("desktop after a bad alias");
        assert_eq!(recovered.directory, PathBuf::from("/Users/me/Desktop"));
        assert_eq!(recovered.select_path, None);

        let window = parse_finder_output("alias failed\n/Users/me/Docs/\n/Users/me/Desktop\n")
            .expect("window after a bad alias");
        assert_eq!(window.directory, PathBuf::from("/Users/me/Docs"));
        assert_eq!(window.select_path, None);
    }

    #[test]
    fn invalid_directory_is_rejected_and_a_real_one_is_kept() {
        let missing = FinderLocation {
            directory: PathBuf::from("/this/spark/finder/directory/does/not/exist"),
            select_path: Some(PathBuf::from(
                "/this/spark/finder/directory/does/not/exist/file.txt",
            )),
        };
        assert_eq!(accept_finder_location(missing), None);

        let root = std::env::temp_dir().join(format!(
            "spark-finder-accept-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("notes.txt"), b"n").unwrap();
        let location = FinderLocation {
            directory: root.clone(),
            select_path: Some(root.join("missing.txt")),
        };
        let accepted = accept_finder_location(location).expect("real directory");
        assert_eq!(accepted.directory, root);
        assert_eq!(accepted.select_path, None);

        let selected = FinderLocation {
            directory: root.clone(),
            select_path: Some(root.join("notes.txt")),
        };
        let accepted = accept_finder_location(selected).expect("selected file");
        assert_eq!(accepted.select_path, Some(root.join("notes.txt")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
