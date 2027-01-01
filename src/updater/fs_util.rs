use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;

use draki_plugin_updater::UpdaterError;

use super::package::LaunchRequest;

/// Accepts a single path segment and rejects traversal or separator characters.
pub fn sanitize_artifact_filename(name: &str) -> Result<String, UpdaterError> {
    let trimmed = name.trim();
    let unsafe_name = trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.len() > 180
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(char::is_control);
    if unsafe_name {
        return Err(unsafe_filename(name));
    }
    Ok(trimmed.to_owned())
}

pub(in crate::updater) fn artifact_filename(raw_url: &str) -> Result<String, UpdaterError> {
    let path = release_path(raw_url);
    let decoded = percent_decode(&path);
    let traverses = decoded.chars().any(char::is_control)
        || decoded.contains('\\')
        || decoded
            .split('/')
            .any(|segment| segment == ".." || segment.contains(".."));
    if traverses {
        return Err(unsafe_filename(raw_url));
    }
    let name = decoded
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or("");
    sanitize_artifact_filename(name).map_err(|_| unsafe_filename(raw_url))
}

pub(in crate::updater) fn release_path(raw: &str) -> String {
    let without_suffix = raw.split(['?', '#']).next().unwrap_or(raw);
    let Some(rest) = without_suffix.split("://").nth(1) else {
        return without_suffix.to_owned();
    };
    match rest.find('/') {
        Some(index) => rest[index..].to_owned(),
        None => String::new(),
    }
}

pub(in crate::updater) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            out.push((high << 4) | low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(in crate::updater) fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(in crate::updater) fn unsafe_filename(raw: &str) -> UpdaterError {
    UpdaterError::InstallFailed(format!("refusing unsafe update filename `{raw}`"))
}

pub(in crate::updater) fn install_io(err: std::io::Error) -> UpdaterError {
    UpdaterError::InstallFailed(err.to_string())
}

pub(in crate::updater) fn write_atomic(
    dir: &Path,
    file_name: &str,
    bytes: &[u8],
) -> Result<PathBuf, UpdaterError> {
    fs::create_dir_all(dir).map_err(install_io)?;
    let dest = dir.join(file_name);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let tmp = dir.join(format!(".{file_name}.{}.{nanos:x}.tmp", std::process::id()));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(install_io(err));
    }
    if dest.exists()
        && let Err(err) = fs::remove_file(&dest)
    {
        let _ = fs::remove_file(&tmp);
        return Err(install_io(err));
    }
    if let Err(err) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(install_io(err));
    }
    Ok(dest)
}

pub(in crate::updater) fn make_executable(path: &Path) -> Result<(), UpdaterError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).map_err(install_io)?.permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).map_err(install_io)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

pub(in crate::updater) fn spawn_launch(plan: &LaunchRequest) -> Result<(), UpdaterError> {
    let mut child = std::process::Command::new(&plan.program)
        .args(&plan.args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|err| {
            UpdaterError::InstallFailed(format!("failed to launch {}: {err}", plan.program))
        })?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
