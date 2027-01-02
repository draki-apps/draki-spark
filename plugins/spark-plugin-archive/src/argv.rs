//! Archive tool argument vectors. Passwords stay in argv, never in a shell string.

use std::path::{Path, PathBuf};

/// Prefixes relative paths with `./` so leading `-` names (or GNU tar `host:file` forms)
/// are never parsed as CLI flags or remote targets.
pub(crate) fn safe_path_arg(path: &Path) -> String {
    let text = path.display().to_string();
    if text.is_empty() {
        return ".".into();
    }
    if path.is_absolute()
        || is_windows_drive_path(&text)
        || text.starts_with("./")
        || text.starts_with("../")
        || text.starts_with(".\\")
        || text.starts_with("..\\")
        || text.starts_with('/')
        || text.starts_with('\\')
    {
        text
    } else {
        format!("./{text}")
    }
}

pub(crate) fn is_windows_drive_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

pub(crate) fn zip_argv(
    destination: &Path,
    relatives: &[PathBuf],
    password: Option<&str>,
) -> Vec<String> {
    let mut args = vec!["-r".into(), "-y".into(), "-q".into()];
    if let Some(password) = password {
        args.push("-P".into());
        args.push(password.to_owned());
    }
    args.push(safe_path_arg(destination));
    args.extend(relatives.iter().map(|path| safe_path_arg(path)));
    args.extend(
        [
            "-x",
            "*.DS_Store",
            "*/.DS_Store",
            "__MACOSX/*",
            "*/__MACOSX/*",
        ]
        .map(str::to_owned),
    );
    args
}

pub(crate) fn unzip_argv(
    archive: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Vec<String> {
    let mut args = vec!["-q".into()];
    if let Some(password) = password {
        args.push("-P".into());
        args.push(password.to_owned());
    }
    args.push("-d".into());
    args.push(safe_path_arg(destination));
    args.push("--".into());
    args.push(safe_path_arg(archive));
    args
}

pub(crate) fn seven_zip_compress(
    destination: &Path,
    relatives: &[PathBuf],
    password: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "a".into(),
        "-tzip".into(),
        "-mem=AES256".into(),
        "-y".into(),
    ];
    if let Some(password) = password {
        args.push(format!("-p{password}"));
    }
    args.push(safe_path_arg(destination));
    args.push("--".into());
    args.extend(relatives.iter().map(|path| safe_path_arg(path)));
    args
}

pub(crate) fn seven_zip_extract(
    archive: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Vec<String> {
    let mut args = vec!["x".into(), "-y".into()];
    if let Some(password) = password {
        args.push(format!("-p{password}"));
    }
    args.push(format!("-o{}", safe_path_arg(destination)));
    args.push("--".into());
    args.push(safe_path_arg(archive));
    args
}

pub(crate) fn tar_list(archive: &Path) -> Vec<String> {
    vec!["-tf".into(), safe_path_arg(archive), "--".into()]
}

pub(crate) fn tar_extract(archive: &Path, destination: &Path) -> Vec<String> {
    vec![
        "-xf".into(),
        safe_path_arg(archive),
        "-C".into(),
        safe_path_arg(destination),
        "--".into(),
    ]
}

pub(crate) fn powershell_compress(destination: &Path, sources: &[String]) -> String {
    let paths = sources
        .iter()
        .map(|path| quote_powershell(path))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Compress-Archive -LiteralPath @({paths}) -DestinationPath {}",
        quote_powershell(&destination.display().to_string())
    )
}

pub(crate) fn powershell_extract(archive: &Path, destination: &Path) -> String {
    format!(
        "Expand-Archive -LiteralPath {} -DestinationPath {}",
        quote_powershell(&archive.display().to_string()),
        quote_powershell(&destination.display().to_string())
    )
}

pub(crate) fn powershell_args(script: &str) -> Vec<String> {
    vec![
        "-NoProfile".into(),
        "-NonInteractive".into(),
        "-Command".into(),
        script.to_owned(),
    ]
}

fn quote_powershell(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

pub(crate) fn is_tar(path: &Path) -> bool {
    let raw = path.display().to_string();
    let name = raw
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(&raw)
        .to_ascii_lowercase();
    name.ends_with(".tar") || name.ends_with(".tar.gz") || name.ends_with(".tgz")
}
