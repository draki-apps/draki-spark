//! Windows `.exe` / `.lnk` target normalization, cache keying, and 64×64 PNG icon extraction.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use std::path::Path;

#[cfg(target_os = "windows")]
const ICON_PX: i32 = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedWindowsTarget {
    pub(super) display_path: String,
    pub(super) cache_key: String,
}

pub(super) fn action_icon(icon_key: &str) -> String {
    let candidates = match icon_key {
        "finder" => sys_candidates(&["explorer.exe"]),
        "vscode" => vscode_candidates(),
        "terminal" => terminal_candidates(),
        _ => return String::new(),
    };
    candidates
        .into_iter()
        .filter(|p| Path::new(p).is_file())
        .map(|p| super::cached_app_icon(&p))
        .find(|icon| !icon.is_empty())
        .unwrap_or_default()
}

fn sys_candidates(rel_names: &[&str]) -> Vec<String> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    let base = root.trim_end_matches(['\\', '/']);
    rel_names
        .iter()
        .map(|rel| format!(r"{base}\{rel}"))
        .collect()
}

fn vscode_candidates() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        out.push(format!(
            r"{}\Programs\Microsoft VS Code\Code.exe",
            local.trim_end_matches(['\\', '/'])
        ));
    }
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(base) = std::env::var(key) {
            out.push(format!(
                r"{}\Microsoft VS Code\Code.exe",
                base.trim_end_matches(['\\', '/'])
            ));
        }
    }
    out
}

fn terminal_candidates() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        out.push(format!(
            r"{}\Microsoft\WindowsApps\wt.exe",
            local.trim_end_matches(['\\', '/'])
        ));
    }
    out.extend(sys_candidates(&[
        r"System32\WindowsPowerShell\v1.0\powershell.exe",
        r"System32\cmd.exe",
    ]));
    out
}

pub(super) fn resolve_target(path: &str) -> Option<NormalizedWindowsTarget> {
    let normalized = normalize_windows_target_path(path)?;
    Path::new(&normalized.display_path)
        .is_file()
        .then_some(normalized)
}

/// Normalizes, validates, and keys a Windows `.exe`, `.lnk`, or `.ico` target path.
pub(super) fn normalize_windows_target_path(raw: &str) -> Option<NormalizedWindowsTarget> {
    let extracted = extract_command_target(raw)?;
    if extracted.is_empty() || extracted.chars().any(char::is_control) {
        return None;
    }
    let mut slashes = extracted.replace('/', "\\");
    if let Some(unc) = slashes
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| slashes.strip_prefix(r"\\?\unc\"))
    {
        slashes = format!(r"\\{unc}");
    } else if let Some(rest) = slashes
        .strip_prefix(r"\\?\")
        .or_else(|| slashes.strip_prefix(r"\\.\"))
    {
        slashes = rest.to_string();
    }
    let display_path = canonicalize_win32_syntax(&slashes)?;
    has_supported_ext(&display_path).then(|| NormalizedWindowsTarget {
        cache_key: format!("windows:{}", display_path.to_lowercase()),
        display_path,
    })
}

fn extract_command_target(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let after = rest[end + 1..].trim();
        if after
            .strip_prefix(',')
            .is_some_and(|idx| !is_icon_index(idx))
        {
            return None;
        }
        return Some(rest[..end].trim());
    }
    if let Some((before, after)) = trimmed.rsplit_once(',')
        && is_icon_index(after)
        && has_supported_ext(before.trim())
    {
        return Some(before.trim());
    }
    let bytes = trimmed.as_bytes();
    for marker in [b".exe ", b".lnk ", b".ico "] {
        if let Some(pos) = bytes
            .windows(marker.len())
            .position(|window| window.eq_ignore_ascii_case(marker))
        {
            return Some(&trimmed[..pos + 4]);
        }
    }
    Some(trimmed)
}

fn is_icon_index(raw: &str) -> bool {
    let digits = raw.trim().strip_prefix('-').unwrap_or_else(|| raw.trim());
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn canonicalize_win32_syntax(input: &str) -> Option<String> {
    let (prefix, remainder, min_segs) = if let Some(unc) = input.strip_prefix(r"\\") {
        (r"\\".to_string(), unc, 3)
    } else {
        let b = input.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' {
            (
                format!("{}:\\", (b[0] as char).to_ascii_uppercase()),
                &input[3..],
                1,
            )
        } else {
            return None;
        }
    };
    let mut segments = Vec::new();
    for part in remainder.split('\\').filter(|p| !p.is_empty() && *p != ".") {
        let cleaned = part.trim_end_matches([' ', '.']);
        if cleaned.is_empty() || cleaned == ".." || has_illegal_char(cleaned) {
            return None;
        }
        segments.push(cleaned);
    }
    (segments.len() >= min_segs).then(|| format!("{prefix}{}", segments.join(r"\")))
}

fn has_illegal_char(segment: &str) -> bool {
    segment.chars().any(|c| {
        c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    })
}

fn has_supported_ext(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 5
        && b[b.len() - 4] == b'.'
        && [b"exe", b"lnk", b"ico"]
            .iter()
            .any(|ext| b[b.len() - 3..].eq_ignore_ascii_case(*ext))
}

#[cfg(target_os = "windows")]
pub(super) fn render_cached_icon(target: &NormalizedWindowsTarget) -> Option<String> {
    let source = Path::new(&target.display_path);
    if !source.is_file() {
        return None;
    }
    let dest = super::cache_destination(&target.cache_key);
    if let (Some(dt), Some(st)) = (super::modified(&dest), super::modified(source))
        && dt >= st
        && super::is_png_file(&dest)
    {
        return Some(dest.to_string_lossy().into_owned());
    }
    if let Some(png) = super::win32::extract_shell_icon_png(&target.display_path, ICON_PX)
        && super::atomic_write_bytes(&dest, "win", &png)
    {
        return Some(dest.to_string_lossy().into_owned());
    }
    powershell_extract_png(&target.display_path, &dest).then(|| dest.to_string_lossy().into_owned())
}

#[cfg(target_os = "windows")]
fn powershell_extract_png(source_path: &str, dest: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    const SCRIPT: &str = concat!(
        "Add-Type -AssemblyName System.Drawing; ",
        "$ico = [System.Drawing.Icon]::ExtractAssociatedIcon($env:SPARK_ICON_SRC); ",
        "if ($null -eq $ico) { exit 1 }; ",
        "$bmp = New-Object System.Drawing.Bitmap(64, 64); ",
        "$g = [System.Drawing.Graphics]::FromImage($bmp); ",
        "$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic; ",
        "$g.Clear([System.Drawing.Color]::Transparent); ",
        "$g.DrawImage($ico.ToBitmap(), 0, 0, 64, 64); ",
        "$g.Dispose(); $ico.Dispose(); ",
        "$bmp.Save($env:SPARK_ICON_OUT, [System.Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()"
    );
    if std::fs::create_dir_all(dest.parent().unwrap_or_else(|| Path::new("."))).is_err() {
        return false;
    }
    let tmp = super::unique_temp_path(dest, "ps");
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.creation_flags(0x0800_0000)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            SCRIPT,
        ])
        .env("SPARK_ICON_SRC", source_path)
        .env("SPARK_ICON_OUT", &tmp);
    let ok = super::run_with_timeout(&mut cmd, super::SUBPROCESS_TIMEOUT)
        && super::is_png_file(&tmp)
        && std::fs::rename(&tmp, dest).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}
