//! Archive names, parents, and non-clobber destinations.

use std::path::{Path, PathBuf};

use super::argv::{is_tar, is_windows_drive_path};
use super::plan::{ArchiveArgs, PASSWORD_MASK, redact};

pub(crate) fn cross_join(directory: &Path, leaf: &str) -> PathBuf {
    let dir_str = directory.display().to_string();
    let sep = if dir_str.contains('\\') && !dir_str.contains('/') {
        '\\'
    } else {
        '/'
    };
    let trimmed = dir_str.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        PathBuf::from(format!("{sep}{leaf}"))
    } else {
        PathBuf::from(format!("{trimmed}{sep}{leaf}"))
    }
}

pub(crate) fn cross_parent(path: &Path) -> Option<PathBuf> {
    let raw = path.display().to_string();
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return None;
    }
    if is_windows_drive_path(&raw) && trimmed.len() == 2 {
        return None;
    }
    let idx = trimmed.rfind(['/', '\\'])?;
    if idx == 0 {
        return Some(PathBuf::from(&trimmed[..1]));
    }
    let head = &trimmed[..idx];
    if head.len() == 2 && head.as_bytes()[1] == b':' {
        Some(PathBuf::from(&trimmed[..idx + 1]))
    } else {
        Some(PathBuf::from(head))
    }
}

pub(crate) fn cross_strip_prefix(path: &str, directory: &Path) -> Option<PathBuf> {
    let dir_raw = directory.display().to_string();
    let dir_trimmed = dir_raw.trim_end_matches(['/', '\\']);
    let path_trimmed = path.trim_end_matches(['/', '\\']);
    if dir_trimmed.is_empty() {
        let rest = path_trimmed.strip_prefix(['/', '\\'])?;
        return (!rest.is_empty()).then(|| PathBuf::from(rest));
    }
    let rest = path_trimmed.strip_prefix(dir_trimmed)?;
    let rel = rest.strip_prefix(['/', '\\'])?;
    (!rel.is_empty()).then(|| PathBuf::from(rel))
}

pub(crate) fn non_clobber(
    directory: &Path,
    stem: &str,
    extension: Option<&str>,
    occupied: &impl Fn(&Path) -> bool,
) -> PathBuf {
    let mut index = 1u32;
    loop {
        let base = if index <= 1 {
            stem.to_owned()
        } else {
            format!("{stem} ({index})")
        };
        let leaf = match extension {
            Some(extension) => format!("{base}.{extension}"),
            None => base,
        };
        let candidate = cross_join(directory, &leaf);
        if !occupied(&candidate) || index >= 10_000 {
            return candidate;
        }
        index += 1;
    }
}

pub(crate) fn sanitize_stem(stem: &str) -> Option<String> {
    let trimmed = stem.trim().trim_matches('.');
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains(':')
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_control)
        || trimmed == ".."
    {
        return None;
    }
    Some(trimmed.to_owned())
}

pub(crate) fn tokenize(input: &str) -> Vec<String> {
    input.split_whitespace().map(str::to_owned).collect()
}

pub(crate) fn is_password_flag(token: &str) -> bool {
    matches!(token, "-p" | "--password" | "--pass")
}

pub(crate) fn assign_password(args: &mut ArchiveArgs, value: &str) {
    if value.is_empty() {
        args.password = None;
        args.password_pending = true;
    } else {
        args.password = Some(value.to_owned());
        args.password_pending = false;
    }
}

pub(crate) fn is_intent_keyword(token: &str) -> bool {
    matches!(
        token.to_ascii_lowercase().as_str(),
        "zip" | "unzip" | "compress" | "extract" | "archive" | "压缩" | "解压"
    )
}

pub(crate) fn looks_like_path(token: &str) -> bool {
    token.starts_with('/')
        || token.starts_with("~/")
        || token.starts_with("~\\")
        || token.starts_with("./")
        || token.starts_with("../")
        || token.starts_with(".\\")
        || token.starts_with("..\\")
        || is_windows_drive_path(token)
        || token.contains('/')
        || token.contains('\\')
}

pub(crate) fn shared_parent(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut parent = None;
    for path in paths {
        let next = cross_parent(path)?;
        parent = Some(match parent {
            None => next,
            Some(current) if current == next => current,
            Some(_) => return None,
        });
    }
    parent
}

pub(crate) fn target_label(paths: &[PathBuf]) -> String {
    match paths {
        [only] => file_name(only),
        many => format!("{} items", many.len()),
    }
}

pub(crate) fn archive_stem(paths: &[PathBuf], output_name: Option<&str>) -> String {
    output_name
        .and_then(sanitize_stem)
        .unwrap_or_else(|| match paths {
            [only] => file_stem(only),
            _ => "Archive".to_owned(),
        })
}

pub(crate) fn single_extractable(paths: &[PathBuf], encrypted: bool) -> Option<&Path> {
    match paths {
        [only] if is_zip_file(only) => Some(only.as_path()),
        [only] if !encrypted && is_tar(only) => Some(only.as_path()),
        _ => None,
    }
}

fn strip_suffix_ascii_icase<'a>(text: &'a str, suffix: &str) -> Option<&'a str> {
    let split = text.len().checked_sub(suffix.len())?;
    let (head, tail) = text.split_at_checked(split)?;
    tail.eq_ignore_ascii_case(suffix).then_some(head)
}

pub(crate) fn is_zip_file(path: &Path) -> bool {
    let name = file_name(path);
    strip_suffix_ascii_icase(&name, ".zip").is_some_and(|head| !head.is_empty())
}

pub(crate) fn file_stem(path: &Path) -> String {
    let name = file_name(path);
    let stripped = strip_suffix_ascii_icase(&name, ".tar.gz")
        .filter(|head| !head.is_empty())
        .or_else(|| strip_suffix_ascii_icase(&name, ".tgz").filter(|head| !head.is_empty()))
        .or_else(|| strip_suffix_ascii_icase(&name, ".tar").filter(|head| !head.is_empty()))
        .or_else(|| strip_suffix_ascii_icase(&name, ".zip").filter(|head| !head.is_empty()))
        .or_else(|| {
            name.rsplit_once('.')
                .and_then(|(head, _)| (!head.is_empty()).then_some(head))
        })
        .unwrap_or(name.as_str());
    sanitize_stem(stripped).unwrap_or_else(|| "archive".to_owned())
}

pub(crate) fn file_name(path: &Path) -> String {
    let raw = path.display().to_string();
    let trimmed = raw.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(&raw)
        .to_owned()
}

pub(crate) fn strip_zip_suffix(name: &str) -> String {
    strip_suffix_ascii_icase(name, ".zip")
        .filter(|head| !head.is_empty())
        .map_or_else(|| name.to_owned(), str::to_owned)
}

pub(crate) fn compress_title(label: &str, archive: &Path, encrypted: bool) -> String {
    let name = file_name(archive);
    if encrypted {
        format!("Compress {label} to {name} (Encrypted)")
    } else {
        format!("Compress {label} to {name}")
    }
}

pub(crate) fn extract_title(archive: &Path, folder: &Path, encrypted: bool) -> String {
    let name = file_name(archive);
    if encrypted {
        format!("Extract {name} (Password)")
    } else {
        format!("Extract {name} to {}/", file_name(folder))
    }
}

pub(crate) fn subtitle_for(directory: &Path, encrypted: bool) -> String {
    let place = file_name(directory);
    if encrypted {
        format!("Encrypted · {PASSWORD_MASK} · {place}")
    } else {
        place
    }
}

pub(crate) fn success_toast(path: &Path, encrypted: bool, secret: Option<&str>) -> String {
    let name = file_name(path);
    let toast = if encrypted {
        format!("Created encrypted {name}")
    } else {
        format!("Created {name}")
    };
    redact(&toast, secret)
}
