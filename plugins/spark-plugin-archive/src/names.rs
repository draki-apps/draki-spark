//! Archive names, parents, and non-clobber destinations.

use std::path::{Path, PathBuf};

use super::plan::{ArchiveArgs, PASSWORD_MASK, redact};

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
        let candidate = match extension {
            Some(extension) => directory.join(format!("{base}.{extension}")),
            None => directory.join(base),
        };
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
        || token.starts_with("./")
        || token.starts_with("../")
        || token.contains('/')
        || token.contains('\\')
}

pub(crate) fn shared_parent(paths: &[PathBuf]) -> Option<PathBuf> {
    let mut parent = None;
    for path in paths {
        let next = if path.is_dir() {
            Some(path.clone())
        } else {
            path.parent().map(Path::to_path_buf)
        };
        let next = next?;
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

pub(crate) fn single_zip(paths: &[PathBuf]) -> Option<&Path> {
    match paths {
        [only] if is_zip_file(only) => Some(only.as_path()),
        _ => None,
    }
}

pub(crate) fn is_zip_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
}

pub(crate) fn file_stem(path: &Path) -> String {
    match path.file_stem() {
        Some(stem) => {
            let owned = stem.to_string_lossy().into_owned();
            if sanitize_stem(&owned).is_some() {
                owned
            } else {
                "archive".to_owned()
            }
        }
        None => "archive".to_owned(),
    }
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub(crate) fn strip_zip_suffix(name: &str) -> String {
    name.strip_suffix(".zip")
        .or_else(|| name.strip_suffix(".ZIP"))
        .unwrap_or(name)
        .to_owned()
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
    let place = directory.display().to_string();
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
