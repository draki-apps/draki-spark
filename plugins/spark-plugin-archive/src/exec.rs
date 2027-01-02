//! Run `zip`, `unzip`, `7z`, `tar`, or `powershell` only after safety checks.

use std::path::{Path, PathBuf};

use spark_plugin_guest::{ExecRequest, ExecResponse, HostApi};

use super::argv::{
    is_tar, powershell_args, powershell_compress, powershell_extract, seven_zip_compress,
    seven_zip_extract, tar_extract, tar_list, unzip_argv, zip_argv,
};
use super::names::{
    cross_join, cross_strip_prefix, file_name, is_zip_file, sanitize_stem, success_toast,
};
use super::plan::{JobPayload, redact};
use super::zip_bytes::ByteSource;
use super::zip_safety::inspect_zip;

pub fn run_job(
    host: &impl HostApi,
    job: &JobPayload,
    password: Option<&str>,
) -> Result<String, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    match job.op.as_str() {
        "compress" => compress(host, job, password),
        "extract" => extract(host, job, password),
        "hint" => Ok("Type a password after -p. It stays masked.".into()),
        other => Err(format!("unsupported archive action `{other}`")),
    }
}

fn validated_stem(raw: &str) -> Result<String, String> {
    match sanitize_stem(raw) {
        Some(clean) if clean == raw => Ok(clean),
        _ => Err("refusing an unsafe archive stem".into()),
    }
}

fn compress(
    host: &impl HostApi,
    job: &JobPayload,
    password: Option<&str>,
) -> Result<String, String> {
    if job.sources.is_empty() {
        return Err("nothing to compress".into());
    }
    let stem = validated_stem(&job.stem)?;
    let directory = PathBuf::from(&job.directory);
    let destination = cross_join(&directory, &format!("{stem}.zip"));
    if occupied(host, &destination) {
        return Err(format!("refusing to overwrite {}", file_name(&destination)));
    }
    let relatives = relative_names(&directory, &job.sources)?;
    let secret = password.filter(|value| !value.is_empty());
    if job.encrypted && secret.is_none() {
        return Err("password expired, run the search again".into());
    }
    let windows = host_os(host).contains("windows");
    let (program, args) = if windows && secret.is_some() {
        ("7z", seven_zip_compress(&destination, &relatives, secret))
    } else if windows {
        (
            "powershell",
            powershell_args(&powershell_compress(&destination, &job.sources)),
        )
    } else {
        ("zip", zip_argv(&destination, &relatives, secret))
    };
    let response = exec(
        host,
        program,
        &args,
        Some(directory.display().to_string()),
        secret,
        &job.directory,
    )?;
    if response.exit_code != 0 {
        return Err(tool_failure(program, &response, secret, &job.directory));
    }
    Ok(success_toast(&destination, secret.is_some(), secret))
}

fn extract(
    host: &impl HostApi,
    job: &JobPayload,
    password: Option<&str>,
) -> Result<String, String> {
    if job.sources.len() != 1 {
        return Err("choose one archive to extract".into());
    }
    let stem = validated_stem(&job.stem)?;
    let archive = PathBuf::from(&job.sources[0]);
    if !is_zip_file(&archive) && !is_tar(&archive) {
        return Err("select a .zip or .tar archive to extract".into());
    }
    let secret = password.filter(|value| !value.is_empty());
    if job.encrypted && secret.is_none() {
        return Err("password expired, run the search again".into());
    }
    let directory = PathBuf::from(&job.directory);
    let destination = cross_join(&directory, &stem);
    if occupied(host, &destination) {
        return Err(format!("refusing to overwrite {}", file_name(&destination)));
    }
    if is_zip_file(&archive) {
        inspect_archive_path(host, &archive.display().to_string())?;
    } else {
        let listed = exec(
            host,
            "tar",
            &tar_list(&archive),
            None,
            secret,
            &job.directory,
        )?;
        if listed.exit_code != 0 {
            return Err(tool_failure("tar", &listed, secret, &job.directory));
        }
        ensure_listing_safe(&String::from_utf8_lossy(&listed.stdout), secret)?;
    }
    let windows = host_os(host).contains("windows");
    let (program, args) = if is_tar(&archive) {
        ("tar", tar_extract(&archive, &destination))
    } else if windows && secret.is_some() {
        ("7z", seven_zip_extract(&archive, &destination, secret))
    } else if windows {
        (
            "powershell",
            powershell_args(&powershell_extract(&archive, &destination)),
        )
    } else {
        ("unzip", unzip_argv(&archive, &destination, secret))
    };
    let response = exec(host, program, &args, None, secret, &job.directory)?;
    if response.exit_code != 0 {
        return Err(tool_failure(program, &response, secret, &job.directory));
    }
    Ok(success_toast(&destination, false, secret))
}

fn ensure_listing_safe(listing: &str, secret: Option<&str>) -> Result<(), String> {
    let mut any = false;
    for line in listing.lines() {
        let name = line.trim();
        if name.is_empty() {
            continue;
        }
        any = true;
        if super::zip_safety::unsafe_zip_path(name.as_bytes()) || !super::plan::entry_is_safe(name)
        {
            let leaf = file_name(Path::new(name));
            return Err(format!(
                "refusing to extract an unsafe path ({})",
                redact(&leaf, secret)
            ));
        }
    }
    if !any {
        return Err("the archive is empty".into());
    }
    Ok(())
}

struct HostBytes<'a, H> {
    host: &'a H,
    path: &'a str,
    length: u64,
}

impl<H: HostApi> ByteSource for HostBytes<'_, H> {
    fn len(&self) -> u64 {
        self.length
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), String> {
        let chunk = self
            .host
            .fs_read_chunk(self.path, offset, buf.len() as u32)
            .map_err(|err| sanitize_host_error(&err, self.path))?;
        if chunk.len() != buf.len() {
            return Err(super::zip_bytes::malformed());
        }
        buf.copy_from_slice(&chunk);
        Ok(())
    }
}

pub fn inspect_archive_path(host: &impl HostApi, path: &str) -> Result<(), String> {
    let stat = host
        .fs_stat(path)
        .map_err(|err| sanitize_host_error(&err, path))?;
    if !stat.exists || !stat.is_file {
        return Err("select a .zip file to extract".into());
    }
    let source = HostBytes {
        host,
        path,
        length: stat.size,
    };
    inspect_zip(&source).map(|_| ())
}

fn exec(
    host: &impl HostApi,
    program: &str,
    args: &[String],
    cwd: Option<String>,
    secret: Option<&str>,
    dir_to_redact: &str,
) -> Result<ExecResponse, String> {
    host.exec_command(&ExecRequest {
        program: program.to_owned(),
        args: args.to_vec(),
        cwd,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(120_000),
    })
    .map_err(|err| sanitize_host_error(&redact(&err, secret), dir_to_redact))
}

fn tool_failure(
    name: &str,
    output: &ExecResponse,
    secret: Option<&str>,
    dir_to_redact: &str,
) -> String {
    if name == "unzip" && output.exit_code == 82 {
        return "Incorrect password".into();
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stderr} {stdout}");
    let lower = combined.to_ascii_lowercase();
    if lower.contains("wrong password")
        || lower.contains("incorrect password")
        || lower.contains("can not open encrypted")
    {
        return "Incorrect password".into();
    }
    let detail = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    let detail = sanitize_host_error(&redact(detail, secret), dir_to_redact);
    if detail.is_empty() {
        format!("{name} failed")
    } else {
        format!("{name} failed: {detail}")
    }
}

fn sanitize_host_error(message: &str, path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return message.trim().to_owned();
    }
    let replacement = file_name(Path::new(trimmed));
    message.replace(trimmed, &replacement).trim().to_owned()
}

fn occupied(host: &impl HostApi, path: &Path) -> bool {
    host.fs_stat(&path.display().to_string())
        .is_ok_and(|stat| stat.exists)
}

fn host_os(host: &impl HostApi) -> String {
    host.get_context()
        .map(|ctx| ctx.os.to_ascii_lowercase())
        .unwrap_or_default()
}

fn relative_names(directory: &Path, sources: &[String]) -> Result<Vec<PathBuf>, String> {
    let mut names = Vec::new();
    for source in sources {
        let relative = cross_strip_prefix(source, directory)
            .or_else(|| {
                Path::new(source)
                    .strip_prefix(directory)
                    .ok()
                    .map(Path::to_path_buf)
            })
            .ok_or_else(|| "refusing a path outside target directory".to_owned())?;
        let rel_str = relative.display().to_string();
        if rel_str.is_empty() || super::zip_safety::unsafe_zip_path(rel_str.as_bytes()) {
            return Err("refusing an unsafe archive name".into());
        }
        names.push(relative);
    }
    Ok(names)
}
