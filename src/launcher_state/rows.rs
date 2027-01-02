#[allow(unused_imports)]
use super::super::{
    ControlChoiceDisplay, DisplayItem, PathBreadcrumbDisplay, PreviewDirEntryDisplay,
    SecondaryActionDisplay, State,
};
#[allow(unused_imports)]
use super::triggers::*;
#[allow(unused_imports)]
use super::types::*;

const MAX_BREADCRUMBS: usize = 4;

/// Splits a browse path into clickable crumbs. More than four segments collapse to
/// `root › … › parent › current` so the 780px path bar stays on one line.
pub(crate) fn build_path_breadcrumbs(raw: &str, last_is_file: bool) -> Vec<PathBreadcrumbDisplay> {
    let shortened = spark_core::files::shorten_home_path(raw.trim());
    let shortened = shortened.trim();
    if shortened.is_empty() {
        return Vec::new();
    }
    if shortened == "~" || shortened == "~/" {
        return vec![PathBreadcrumbDisplay {
            label: "~".to_string(),
            path: "~/".to_string(),
        }];
    }
    if shortened == "/" {
        return vec![PathBreadcrumbDisplay {
            label: "/".to_string(),
            path: "/".to_string(),
        }];
    }

    let (root_label, root_path, rest) = if let Some(rest) = shortened.strip_prefix("~/") {
        ("~", "~/", rest)
    } else if let Some(rest) = shortened.strip_prefix('/') {
        ("/", "/", rest)
    } else {
        ("", "", shortened)
    };
    let last_is_file = last_is_file && !shortened.ends_with('/');
    let parts: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
    if parts.is_empty() && root_label.is_empty() {
        return Vec::new();
    }
    if parts.is_empty() {
        return vec![PathBreadcrumbDisplay {
            label: root_label.to_string(),
            path: root_path.to_string(),
        }];
    }

    let mut crumbs = Vec::new();
    if !root_label.is_empty() {
        crumbs.push(PathBreadcrumbDisplay {
            label: root_label.to_string(),
            path: root_path.to_string(),
        });
    }
    let mut acc = if root_path == "~/" {
        "~".to_string()
    } else {
        String::new()
    };
    let last_index = parts.len() - 1;
    for (index, part) in parts.iter().enumerate() {
        acc = if root_path == "/" && acc.is_empty() {
            format!("/{part}")
        } else if acc.is_empty() {
            (*part).to_string()
        } else {
            format!("{acc}/{part}")
        };
        let is_file = last_is_file && index == last_index;
        let path = if is_file {
            acc.clone()
        } else {
            format!("{acc}/")
        };
        crumbs.push(PathBreadcrumbDisplay {
            label: (*part).to_string(),
            path,
        });
    }
    collapse_breadcrumbs(crumbs)
}

pub(crate) fn collapse_breadcrumbs(
    crumbs: Vec<PathBreadcrumbDisplay>,
) -> Vec<PathBreadcrumbDisplay> {
    if crumbs.len() <= MAX_BREADCRUMBS {
        return crumbs;
    }
    vec![
        crumbs[0].clone(),
        PathBreadcrumbDisplay {
            label: "…".to_string(),
            path: String::new(),
        },
        crumbs[crumbs.len() - 2].clone(),
        crumbs[crumbs.len() - 1].clone(),
    ]
}

pub(crate) fn displayed_path_is_file(path: &str, kind: &str, name: &str) -> bool {
    let path = path.trim();
    if path.is_empty() || path.ends_with('/') || path == "~" || path == "/" {
        return false;
    }
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if matches!(kind, "directory" | "folder") {
        return !name.is_empty() && base != name;
    }
    true
}

pub(crate) fn icon_category_for_item(
    icon_key: &str,
    kind: &str,
    path: &str,
    title: &str,
) -> String {
    let is_dir = matches!(icon_key, "folder") || matches!(kind, "folder" | "directory");
    let is_file = icon_key == "file" || kind == "file";
    if !is_dir && !is_file {
        return String::new();
    }
    let name = if path.is_empty() { title } else { path };
    file_icon_category(name, is_dir).to_string()
}

/// Matches fastnet `resolveFileIconCategory`: directories are folders, and a
/// leading or trailing dot means a generic file (so `.env` stays `file`).
pub(crate) fn file_icon_category(name: &str, is_directory: bool) -> &'static str {
    if is_directory {
        return "folder";
    }
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_lowercase();
    let Some((stem, ext)) = base.rsplit_once('.') else {
        return "file";
    };
    if stem.is_empty() || ext.is_empty() {
        return "file";
    }
    match ext {
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "heif" | "avif" | "bmp"
        | "ico" | "tiff" | "tif" => "image",
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "wmv" | "flv" => "video",
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "opus" | "wma" => "audio",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "7z" | "rar" => "archive",
        "doc" | "docx" | "odt" | "rtf" | "pages" => "document",
        "xls" | "xlsx" | "csv" | "ods" | "numbers" => "spreadsheet",
        "ppt" | "pptx" | "key" | "odp" => "presentation",
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "rs" | "py" | "go" | "c" | "cc" | "cpp"
        | "h" | "hpp" | "java" | "kt" | "kts" | "swift" | "rb" | "php" | "cs" | "sh" | "bash"
        | "zsh" | "json" | "yaml" | "yml" | "toml" | "xml" | "html" | "htm" | "css" | "scss"
        | "sql" | "proto" | "idl" => "code",
        "txt" | "md" | "mdx" | "markdown" | "log" | "ini" | "cfg" | "conf" | "env" => "text",
        _ => "file",
    }
}

pub(crate) fn primary_action_label(kind: &str, action: &str) -> &'static str {
    match action {
        "complete_query" => "Open",
        "paste_text" => "Paste",
        "copy_text" if kind == "calc" => "Copy Result",
        "copy_text" => "Copy",
        "run_system" | "execute_plugin" => "Run",
        "open_url" if kind == "web" => "Search",
        "open_url" => "Open Link",
        "reveal" => "Reveal",
        "copy_path" => "Copy Path",
        _ => match kind {
            "app" => "Open App",
            "file" => "Open File",
            "folder" | "directory" => "Open Folder",
            "setting" => "Open Setting",
            "web" => "Search",
            "calc" => "Copy Result",
            "clipboard" => "Paste",
            "system" | "plugin" => "Run",
            _ => "Open",
        },
    }
}

pub(crate) fn selection_footer(item: &DisplayItem) -> SelectionFooter {
    let kind = item.kind.as_str();
    let action = item.primary_action.as_str();
    let has_path = !item.path.is_empty();
    let path_kind = matches!(kind, "app" | "file" | "folder" | "directory");
    let setting = kind == "setting";
    SelectionFooter {
        primary_action: item.primary_action.clone(),
        primary_label: primary_action_label(kind, action).to_string(),
        can_reveal: !setting && (item.can_reveal || (path_kind && has_path)),
        can_preview: (has_path
            && (matches!(kind, "file" | "folder" | "directory")
                || clipboard_image_on_disk(kind, &item.path)))
            || super::preview::preview_rich::can_rich_preview_item(item),
        can_copy_path: !setting && (item.can_copy_path || (path_kind && has_path)),
    }
}

pub(crate) fn map_items(items: Vec<crate::runtime_bridge::SnapshotItem>) -> Vec<DisplayItem> {
    items
        .into_iter()
        .map(|item| {
            let icon_category =
                icon_category_for_item(&item.icon_key, &item.kind, &item.path, &item.title);
            let swatch = color_swatch(&item.icon_key, &item.badge);
            DisplayItem {
                id: item.id,
                title: single_line(&item.title),
                subtitle: single_line(&item.subtitle),
                kind: item.kind,
                icon_key: item.icon_key,
                icon_path: item.icon_path,
                icon_category,
                badge: item.badge,
                swatch,
                path: item.path,
                preview_text: item.preview_text,
                autocomplete: item.autocomplete,
                primary_action: item.primary_action,
                can_reveal: item.can_reveal,
                can_copy_path: item.can_copy_path,
                secondary_actions: map_secondary_displays(item.secondary_actions),
                control_kind: item.control_kind,
                control_checked: item.control_checked,
                control_value: item.control_value,
                control_options: item
                    .control_options
                    .into_iter()
                    .map(|choice| ControlChoiceDisplay {
                        value: choice.value,
                        label: choice.label,
                    })
                    .collect(),
            }
        })
        .collect()
}

#[allow(unused_imports)]
pub(crate) use super::vim::{
    alt_slot_hint, alt_slot_hint_for_os, format_secondary_tooltip_for_os, format_shortcut_for_os,
    normalize_action_label_for_os, reveal_label_for_os, revealed_toast_for_os,
};

pub(crate) fn map_secondary_displays(
    actions: Vec<crate::runtime_bridge::SecondaryActionSnapshot>,
) -> Vec<SecondaryActionDisplay> {
    map_secondary_displays_for_os(std::env::consts::OS, actions)
}

pub(crate) fn map_secondary_displays_for_os(
    os: &str,
    actions: Vec<crate::runtime_bridge::SecondaryActionSnapshot>,
) -> Vec<SecondaryActionDisplay> {
    actions
        .into_iter()
        .take(LEAP_LETTERS.len())
        .enumerate()
        .map(|(index, action)| {
            let slot_one_based = index + 1;
            let label = normalize_action_label_for_os(os, &action.label);
            let shortcut_hint = format_shortcut_for_os(os, &action.shortcut_hint);
            let tooltip = if os == "macos" && !action.tooltip.is_empty() {
                action.tooltip
            } else {
                format_secondary_tooltip_for_os(os, &label, slot_one_based, &shortcut_hint)
            };
            SecondaryActionDisplay {
                letter: LEAP_LETTERS[index].to_string(),
                slot_hint: alt_slot_hint_for_os(os, slot_one_based),
                id: action.id,
                label,
                shortcut_hint,
                icon_key: action.icon_key,
                icon_path: action.icon_path,
                tooltip,
            }
        })
        .collect()
}

pub(crate) fn map_preview_entries(
    entries: Vec<crate::runtime_bridge::PreviewDirEntrySnapshot>,
) -> Vec<PreviewDirEntryDisplay> {
    entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| PreviewDirEntryDisplay {
            icon_category: file_icon_category(&entry.name, entry.is_dir).to_string(),
            leap_key: PREVIEW_LEAP_KEYS
                .get(index)
                .copied()
                .unwrap_or("")
                .to_string(),
            name: entry.name,
            path: entry.path,
            is_dir: entry.is_dir,
            meta: entry.meta,
        })
        .collect()
}

pub(crate) fn next_control_value(options: &[ControlChoiceDisplay], current: &str) -> String {
    if options.is_empty() {
        return String::new();
    }
    let next = options
        .iter()
        .position(|choice| choice.value == current)
        .map(|index| (index + 1) % options.len())
        .unwrap_or(0);
    options[next].value.clone()
}

pub(crate) fn color_swatch(icon_key: &str, badge: &str) -> String {
    if icon_key != "palette" {
        return String::new();
    }
    let trimmed = badge.trim();
    if is_hex_color(trimmed) {
        trimmed.to_string()
    } else {
        String::new()
    }
}

pub(crate) fn is_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn single_line(text: &str) -> String {
    text.replace("\r\n", " ")
        .replace(['\r', '\n', '\t'], " ")
        .trim()
        .to_string()
}
