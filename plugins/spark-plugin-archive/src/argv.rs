//! Archive tool argument vectors. Passwords stay in argv, never in a shell string.

use std::path::{Path, PathBuf};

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
    args.push(destination.display().to_string());
    args.extend(relatives.iter().map(|path| path.display().to_string()));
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
    args.push(archive.display().to_string());
    args.push("-d".into());
    args.push(destination.display().to_string());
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
    args.push(destination.display().to_string());
    args.push("--".into());
    args.extend(relatives.iter().map(|path| format!("./{}", path.display())));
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
    args.push(format!("-o{}", destination.display()));
    args.push(archive.display().to_string());
    args
}

pub(crate) fn tar_list(archive: &Path) -> Vec<String> {
    vec!["-tf".into(), archive.display().to_string()]
}

pub(crate) fn tar_extract(archive: &Path, destination: &Path) -> Vec<String> {
    vec![
        "-xf".into(),
        archive.display().to_string(),
        "-C".into(),
        destination.display().to_string(),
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
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    name.ends_with(".tar") || name.ends_with(".tar.gz") || name.ends_with(".tgz")
}
