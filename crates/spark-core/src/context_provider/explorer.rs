use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::time::Duration;

use super::{ActiveContext, FrontmostAppRef};

const SELECTION_MARK: &str = "---selection---";
const WINDOW_MARK: &str = "---window---";
const DESKTOP_MARK: &str = "---desktop---";

#[cfg(target_os = "windows")]
const EXPLORER_TIMEOUT: Duration = Duration::from_millis(450);

#[cfg(target_os = "windows")]
const EXPLORER_PS_SCRIPT: &str = r#"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$shell = New-Object -ComObject Shell.Application
$wins = @()
try { $wins = @($shell.Windows() | Where-Object { $_ -ne $null -and $_.Document -ne $null }) } catch {}
$win = $null
if ($env:SPARK_TARGET_HWND) {
  $win = $wins | Where-Object { [string]$_.HWND -eq $env:SPARK_TARGET_HWND } | Select-Object -First 1
}
if (-not $win) {
  $win = $wins | Select-Object -First 1
}
Write-Output "---selection---"
if ($win -and $win.Document) {
  try {
    foreach ($item in $win.Document.SelectedItems()) {
      if ($item -and $item.Path) { Write-Output $item.Path }
    }
  } catch {}
}
Write-Output "---window---"
if ($win) {
  try {
    if ($win.Document -and $win.Document.Folder -and $win.Document.Folder.Self -and $win.Document.Folder.Self.Path) {
      Write-Output $win.Document.Folder.Self.Path
    } elseif ($win.LocationURL) {
      Write-Output $win.LocationURL
    }
  } catch {}
}
Write-Output "---desktop---"
Write-Output ([Environment]::GetFolderPath('Desktop'))"#;

pub(super) fn resolve_explorer_hwnd_target(
    pre_summon_hwnd: Option<isize>,
    live_hwnd: impl FnOnce() -> isize,
    class_of: impl Fn(isize) -> Option<String>,
) -> (Option<isize>, bool) {
    let hwnd = pre_summon_hwnd
        .filter(|handle| *handle != 0)
        .unwrap_or_else(live_hwnd);
    let Some(class) = class_of(hwnd) else {
        return (None, false);
    };
    if matches!(class.as_str(), "CabinetWClass" | "ExploreWClass") {
        (Some(hwnd), false)
    } else if matches!(class.as_str(), "Progman" | "WorkerW") {
        (None, true)
    } else {
        (None, false)
    }
}

#[cfg(target_os = "windows")]
pub(super) fn probe_windows_explorer(app: &FrontmostAppRef) -> Option<ActiveContext> {
    let pre_hwnd = crate::SummonContext::pre_summon_hwnd_for(app)
        .map(|handle| handle as isize)
        .filter(|handle| *handle != 0);
    let (target_hwnd, is_desktop) = resolve_explorer_hwnd_target(
        pre_hwnd,
        super::win32_ffi::external_foreground_window,
        super::win32_ffi::window_class_name,
    );
    if is_desktop
        && target_hwnd.is_none()
        && let Some(desktop) = dirs::desktop_dir().filter(|dir| dir.is_dir())
    {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(desktop),
            Vec::new(),
        ));
    }
    let hwnd_env = target_hwnd.map(|hwnd| hwnd.to_string()).unwrap_or_default();
    let envs: &[(&str, &str)] = if hwnd_env.is_empty() {
        &[]
    } else {
        &[("SPARK_TARGET_HWND", hwnd_env.as_str())]
    };
    let args = [
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        EXPLORER_PS_SCRIPT,
    ];
    let bytes =
        super::platform::run_command_with_env("powershell.exe", &args, envs, EXPLORER_TIMEOUT)
            .or_else(|| {
                super::platform::run_command_with_env("pwsh.exe", &args, envs, EXPLORER_TIMEOUT)
            })?;
    let stdout = String::from_utf8_lossy(&bytes);
    explorer_context_from_output(&stdout, app, Path::exists, Path::is_dir)
}

#[derive(Default)]
struct ExplorerPaths {
    selection: Vec<PathBuf>,
    window: Option<PathBuf>,
    desktop: Option<PathBuf>,
}

#[derive(Clone, Copy)]
enum Section {
    None,
    Selection,
    Window,
    Desktop,
}

pub(super) fn explorer_context_from_output(
    stdout: &str,
    app: &FrontmostAppRef,
    exists: impl Fn(&Path) -> bool,
    is_dir: impl Fn(&Path) -> bool,
) -> Option<ActiveContext> {
    let parsed = parse_explorer_output(stdout);
    let selected = dedup_paths(parsed.selection.into_iter().filter(|path| exists(path)));
    if let Some(first) = selected.first()
        && let Some(parent) = windows_parent_path(&first.to_string_lossy())
        && is_dir(&parent)
    {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(parent),
            selected,
        ));
    }
    if let Some(dir) = parsed.window.filter(|path| is_dir(path)) {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(dir),
            Vec::new(),
        ));
    }
    if let Some(dir) = parsed.desktop.filter(|path| is_dir(path)) {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(dir),
            Vec::new(),
        ));
    }
    None
}

fn parse_explorer_output(stdout: &str) -> ExplorerPaths {
    let mut section = Section::None;
    let mut paths = ExplorerPaths::default();
    for line in stdout.lines() {
        let trimmed = line.trim();
        match trimmed {
            SELECTION_MARK => {
                section = Section::Selection;
                continue;
            }
            WINDOW_MARK => {
                section = Section::Window;
                continue;
            }
            DESKTOP_MARK => {
                section = Section::Desktop;
                continue;
            }
            _ => {}
        }
        let Some(path) = parse_windows_explorer_path(trimmed) else {
            continue;
        };
        match section {
            Section::Selection => paths.selection.push(path),
            Section::Window if paths.window.is_none() => paths.window = Some(path),
            Section::Desktop if paths.desktop.is_none() => paths.desktop = Some(path),
            _ => {}
        }
    }
    paths
}

pub(super) fn parse_windows_explorer_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() || trimmed.starts_with("::{") || trimmed.starts_with("shell:") {
        return None;
    }
    if let Some(rest) = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("FILE:///"))
    {
        let decoded = percent_decode_utf8(rest)?;
        let win = decoded.replace('/', "\\");
        return normalize_win_path(&win);
    }
    if let Some(rest) = trimmed
        .strip_prefix("file://")
        .or_else(|| trimmed.strip_prefix("FILE://"))
    {
        let decoded = percent_decode_utf8(rest)?;
        let unc = format!(r"\\{}", decoded.replace('/', "\\"));
        return normalize_win_path(&unc);
    }
    normalize_win_path(trimmed)
}

fn normalize_win_path(raw: &str) -> Option<PathBuf> {
    let unified = raw.replace('/', "\\");
    let bytes = unified.as_bytes();
    let is_drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let is_unc = unified.starts_with(r"\\") && unified.len() > 3;
    if !is_drive && !is_unc {
        return None;
    }
    let cleaned = if is_drive && unified.len() == 3 {
        unified
    } else {
        unified.trim_end_matches('\\').to_owned()
    };
    (!cleaned.is_empty()).then(|| PathBuf::from(cleaned))
}

pub(super) fn windows_parent_path(raw: &str) -> Option<PathBuf> {
    let normalized = normalize_win_path(raw)?;
    let text = normalized.to_string_lossy();
    let bytes = text.as_bytes();
    if bytes.len() == 3 && bytes[1] == b':' && bytes[2] == b'\\' {
        return None;
    }
    let idx = text.rfind('\\')?;
    if idx == 2 && bytes.get(1) == Some(&b':') {
        return Some(PathBuf::from(&text[..=2]));
    }
    if text.starts_with(r"\\") && idx <= 2 {
        return None;
    }
    Some(PathBuf::from(&text[..idx]))
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn dedup_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        if seen.insert(path.clone()) {
            out.push(path);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::{Path, PathBuf};

    use super::super::support::app_ref;
    use super::{
        explorer_context_from_output, parse_windows_explorer_path, resolve_explorer_hwnd_target,
        windows_parent_path,
    };

    #[test]
    fn parses_windows_explorer_paths_file_urls_unc_and_rejects_clsids() {
        assert_eq!(
            parse_windows_explorer_path(r"C:\Work\Spark\Cargo.toml"),
            Some(PathBuf::from(r"C:\Work\Spark\Cargo.toml"))
        );
        assert_eq!(
            parse_windows_explorer_path("file:///C:/Work/My%20Docs/%E8%AF%B4%E6%98%8E.txt"),
            Some(PathBuf::from(r"C:\Work\My Docs\说明.txt"))
        );
        assert_eq!(
            parse_windows_explorer_path(r"\\nas\team\releases\"),
            Some(PathBuf::from(r"\\nas\team\releases"))
        );
        assert_eq!(
            parse_windows_explorer_path("file://nas/team/releases/app.zip"),
            Some(PathBuf::from(r"\\nas\team\releases\app.zip"))
        );
        assert_eq!(
            windows_parent_path(r"C:\notes.txt"),
            Some(PathBuf::from(r"C:\"))
        );
        assert!(parse_windows_explorer_path("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").is_none());
        assert!(parse_windows_explorer_path("shell:RecycleBinFolder").is_none());
    }

    #[test]
    fn explorer_context_resolves_selection_window_url_and_desktop_fallback() {
        let app = app_ref(Some(r"C:\Windows\explorer.exe"), Some("File Explorer"));
        let docs = PathBuf::from(r"C:\Work\Docs");
        let desktop = PathBuf::from(r"C:\Work\Desktop");
        let report = PathBuf::from(r"C:\Work\Docs\report.pdf");
        let dirs = [docs.clone(), desktop.clone()];
        let files = [report.clone()];
        let exists = |p: &Path| dirs.iter().any(|d| d == p) || files.iter().any(|f| f == p);
        let is_dir = |p: &Path| dirs.iter().any(|d| d == p);

        let with_sel = "---selection---\r\nC:\\Work\\Docs\\report.pdf\r\nC:\\Work\\Docs\\report.pdf\r\n---window---\r\nC:\\Work\\Docs\r\n---desktop---\r\nC:\\Work\\Desktop\r\n";
        let ctx = explorer_context_from_output(with_sel, &app, exists, is_dir).expect("selection");
        assert_eq!(ctx.provider_id, "finder");
        assert_eq!(ctx.active_dir.as_deref(), Some(docs.as_path()));
        assert_eq!(ctx.selected_files, vec![report]);

        let url_only = "---selection---\n---window---\nfile:///C:/Work/Docs/\n---desktop---\n";
        let win_ctx = explorer_context_from_output(url_only, &app, exists, is_dir).expect("url");
        assert_eq!(win_ctx.active_dir.as_deref(), Some(docs.as_path()));
        assert!(win_ctx.selected_files.is_empty());

        let clsid_window = "---selection---\n---window---\n::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\n---desktop---\nC:\\Work\\Desktop\n";
        let desk_ctx =
            explorer_context_from_output(clsid_window, &app, exists, is_dir).expect("desktop");
        assert_eq!(desk_ctx.active_dir.as_deref(), Some(desktop.as_path()));
    }

    #[test]
    fn pre_summon_explorer_hwnd_takes_precedence_over_post_summon_foreground_window() {
        let class_of = |hwnd: isize| match hwnd {
            0x30030 => Some("CabinetWClass".to_owned()),
            0x30031 => Some("ExploreWClass".to_owned()),
            0x10010 => Some("WorkerW".to_owned()),
            0x99999 => Some("SparkLauncherWindow".to_owned()),
            _ => None,
        };
        let probe = |pre: Option<isize>, live: isize| {
            let called = Cell::new(false);
            let res = resolve_explorer_hwnd_target(
                pre,
                || {
                    called.set(true);
                    live
                },
                class_of,
            );
            (res, called.get())
        };
        assert_eq!(
            probe(Some(0x30030), 0x99999),
            ((Some(0x30030), false), false)
        );
        assert_eq!(
            probe(Some(0x30031), 0x99999),
            ((Some(0x30031), false), false)
        );
        assert_eq!(probe(Some(0x10010), 0x99999), ((None, true), false));
        assert_eq!(probe(Some(0xdead), 0x30030), ((None, false), false));
        assert_eq!(probe(Some(0), 0x30030), ((Some(0x30030), false), true));
        assert_eq!(probe(None, 0x99999), ((None, false), true));
    }
}
