use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::time::Duration;

use super::{ActiveContext, FrontmostAppRef};

#[cfg(target_os = "linux")]
const NAUTILUS_TIMEOUT: Duration = Duration::from_millis(220);

pub(super) fn select_nautilus_window_title(
    pre_summon_title: Option<String>,
    live_title: impl FnOnce() -> Option<String>,
) -> Option<String> {
    if let Some(title) = pre_summon_title.filter(|text| !text.trim().is_empty()) {
        return Some(title);
    }
    live_title()
}

#[cfg(target_os = "linux")]
pub(super) fn probe_gnome_nautilus(app: &FrontmostAppRef) -> Option<ActiveContext> {
    let selection = read_runtime_nautilus_selection();
    let open_dirs: Vec<PathBuf> = query_file_manager1_open_locations()
        .into_iter()
        .filter_map(|uri| resolve_uri_or_gvfs_path(&uri))
        .collect();
    let title = select_nautilus_window_title(
        crate::SummonContext::pre_summon_title_for(app),
        query_focused_nautilus_title,
    );
    let home = dirs::home_dir();
    let proc_cwd = app
        .pid
        .filter(|pid| *pid > 0)
        .and_then(|pid| std::fs::read_link(format!("/proc/{pid}/cwd")).ok());
    let inputs = NautilusInputs {
        selection: &selection,
        open_dirs: &open_dirs,
        window_title: title.as_deref(),
        home_dir: home.as_deref(),
        proc_cwd: proc_cwd.as_deref(),
    };
    nautilus_context_from_inputs(app, &inputs, Path::exists, Path::is_dir)
}

pub(super) struct NautilusInputs<'a> {
    pub selection: &'a [PathBuf],
    pub open_dirs: &'a [PathBuf],
    pub window_title: Option<&'a str>,
    pub home_dir: Option<&'a Path>,
    pub proc_cwd: Option<&'a Path>,
}

pub(super) fn nautilus_context_from_inputs(
    app: &FrontmostAppRef,
    inputs: &NautilusInputs<'_>,
    exists: impl Fn(&Path) -> bool,
    is_dir: impl Fn(&Path) -> bool,
) -> Option<ActiveContext> {
    let mut seen = HashSet::new();
    let selected: Vec<PathBuf> = inputs
        .selection
        .iter()
        .filter(|p| exists(p) && seen.insert((*p).clone()))
        .cloned()
        .collect();
    if let Some(first) = selected.first()
        && let Some(parent) = super::paths::parent_directory(first)
        && is_dir(&parent)
    {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(parent),
            selected,
        ));
    }
    let dir = resolve_nautilus_directory(
        inputs.open_dirs,
        inputs.window_title,
        inputs.home_dir,
        inputs.proc_cwd,
        &is_dir,
    )?;
    Some(super::paths::make_context(
        super::provider::FINDER_ID,
        app,
        Some(dir),
        Vec::new(),
    ))
}

pub(super) fn resolve_nautilus_directory(
    open_dirs: &[PathBuf],
    window_title: Option<&str>,
    home_dir: Option<&Path>,
    proc_cwd: Option<&Path>,
    is_dir: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(title) = window_title.and_then(clean_nautilus_title) {
        if title.starts_with('/') {
            let direct = super::paths::normalize_path(PathBuf::from(title));
            if is_dir(&direct) {
                return Some(direct);
            }
        }
        if let Some(rest) = title.strip_prefix("~/")
            && let Some(expanded) = home_dir.map(|h| h.join(rest)).filter(|p| is_dir(p))
        {
            return Some(expanded);
        }
        if (title == "~" || title.eq_ignore_ascii_case("Home"))
            && let Some(home) = home_dir.filter(|dir| is_dir(dir))
        {
            return Some(home.to_path_buf());
        }
        if let Some(matched) = open_dirs
            .iter()
            .find(|dir| is_dir(dir) && dir.file_name().and_then(|n| n.to_str()) == Some(title))
        {
            return Some(matched.clone());
        }
        if let Some(candidate) = home_dir.map(|h| h.join(title)).filter(|p| is_dir(p)) {
            return Some(candidate);
        }
    }
    open_dirs
        .iter()
        .find(|dir| is_dir(dir))
        .cloned()
        .or_else(|| proc_cwd.filter(|dir| is_dir(dir)).map(Path::to_path_buf))
}

fn clean_nautilus_title(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_suffix(" — Files")
        .or_else(|| trimmed.strip_suffix(" - Files"))
        .or_else(|| trimmed.strip_suffix(" — Nautilus"))
        .or_else(|| trimmed.strip_suffix(" - Nautilus"))
        .unwrap_or(trimmed)
        .trim();
    (!stripped.is_empty() && !matches!(stripped, "Files" | "Nautilus")).then_some(stripped)
}

pub(super) fn parse_gdbus_open_locations(stdout: &str) -> Vec<String> {
    let mut uris = Vec::new();
    let mut chars = stdout.chars();
    while let Some(ch) = chars.next() {
        if ch != '\'' && ch != '"' {
            continue;
        }
        let quote = ch;
        let mut unescaped = String::new();
        let mut closed = false;
        while let Some(inner) = chars.next() {
            if inner == '\\' {
                if let Some(escaped) = chars.next() {
                    unescaped.push(escaped);
                }
                continue;
            }
            if inner == quote {
                closed = true;
                break;
            }
            unescaped.push(inner);
        }
        if !closed {
            break;
        }
        let token = unescaped.trim();
        if token.contains("://") && !uris.iter().any(|existing| existing == token) {
            uris.push(token.to_owned());
        }
    }
    uris
}

pub(super) fn unquote_gvariant_scalar(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let quote = trimmed
        .chars()
        .next()
        .filter(|ch| matches!(ch, '\'' | '"'))?;
    let inner = trimmed.strip_prefix(quote)?.strip_suffix(quote)?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(escaped) = chars.next() {
                out.push(escaped);
            }
        } else {
            out.push(ch);
        }
    }
    (!out.trim().is_empty()).then(|| out.trim().to_owned())
}

pub(super) fn gio_info_argv(uri: &str) -> [&str; 4] {
    [
        "info",
        "--attributes=standard::display-name,standard::type",
        "--",
        uri,
    ]
}

pub(super) fn parse_gio_info_local_path(stdout: &str) -> Option<PathBuf> {
    stdout.lines().find_map(|line| {
        let path = line.trim().strip_prefix("local path:")?.trim();
        path.starts_with('/')
            .then(|| super::paths::normalize_path(PathBuf::from(path)))
    })
}

#[cfg_attr(not(any(target_os = "linux", all(test, unix))), allow(dead_code))]
pub(super) fn parse_selection_lines(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                return None;
            }
            if let Ok(url) = url::Url::parse(t) {
                (url.scheme() == "file")
                    .then(|| url.to_file_path().ok())
                    .flatten()
                    .map(super::paths::normalize_path)
            } else {
                t.starts_with('/')
                    .then(|| super::paths::normalize_path(PathBuf::from(t)))
            }
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn query_file_manager1_open_locations() -> Vec<String> {
    super::platform::run_command_utf8(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.freedesktop.FileManager1",
            "--object-path",
            "/org/freedesktop/FileManager1",
            "--method",
            "org.freedesktop.DBus.Properties.Get",
            "org.freedesktop.FileManager1",
            "OpenLocations",
        ],
        NAUTILUS_TIMEOUT,
    )
    .as_deref()
    .map(parse_gdbus_open_locations)
    .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn resolve_uri_or_gvfs_path(uri: &str) -> Option<PathBuf> {
    if let Ok(parsed) = url::Url::parse(uri)
        && parsed.scheme() == "file"
    {
        return parsed.to_file_path().ok().map(super::paths::normalize_path);
    }
    let info = super::platform::run_command_utf8("gio", &gio_info_argv(uri), NAUTILUS_TIMEOUT)?;
    parse_gio_info_local_path(&info)
}

#[cfg(target_os = "linux")]
fn query_focused_nautilus_title() -> Option<String> {
    let self_pid = std::process::id();
    let eval = format!(
        "(() => {{ const w = global.display.get_focus_window(); return (w && w.get_pid() !== {self_pid}) ? (w.get_title() || '') : ''; }})()"
    );
    if let Some(out) = super::platform::run_command_utf8(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.gnome.Shell",
            "--object-path",
            "/org/gnome/Shell",
            "--method",
            "org.gnome.Shell.Eval",
            &eval,
        ],
        NAUTILUS_TIMEOUT,
    ) && let Some(inner) = out.trim().strip_prefix("(true,")
        && let Some(scalar) = inner.strip_suffix(')')
        && let Some(title) = unquote_gvariant_scalar(scalar)
    {
        return Some(title);
    }
    let root = super::platform::run_command_utf8(
        "xprop",
        &["-root", "-notype", "_NET_ACTIVE_WINDOW"],
        NAUTILUS_TIMEOUT,
    )?;
    let hex = root
        .split_whitespace()
        .find(|tok| tok.starts_with("0x") && *tok != "0x0")?
        .trim_end_matches(',');
    let props = super::platform::run_command_utf8(
        "xprop",
        &[
            "-id",
            hex,
            "-notype",
            "_NET_WM_PID",
            "_NET_WM_NAME",
            "WM_NAME",
        ],
        NAUTILUS_TIMEOUT,
    )?;
    let is_self = props.lines().any(|line| {
        line.trim()
            .strip_prefix("_NET_WM_PID")
            .and_then(|rest| rest.split_once('='))
            .and_then(|(_, rhs)| rhs.trim().parse::<u32>().ok())
            == Some(self_pid)
    });
    if is_self {
        return None;
    }
    props.lines().find_map(|line| {
        let trimmed = line.trim();
        if !trimmed.starts_with("_NET_WM_NAME") && !trimmed.starts_with("WM_NAME") {
            return None;
        }
        let title = trimmed.split_once('=')?.1.trim().trim_matches('"');
        (!title.is_empty()).then(|| title.to_owned())
    })
}

#[cfg(target_os = "linux")]
fn read_runtime_nautilus_selection() -> Vec<PathBuf> {
    let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
        return Vec::new();
    };
    let path = Path::new(&runtime_dir)
        .join("spark")
        .join("nautilus-selection");
    let fresh = std::fs::metadata(&path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|age| age <= Duration::from_secs(30));
    if !fresh {
        return Vec::new();
    }
    std::fs::read_to_string(path)
        .ok()
        .as_deref()
        .map(parse_selection_lines)
        .unwrap_or_default()
}
