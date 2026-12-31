//! Context-aware ZIP compression and extraction.
//!
//! Files and folders are archived with `zip` and extracted with `unzip` through
//! argument vectors. Passwords never go through a shell, a toast, or a log line.

#![allow(dead_code)]

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "archive-compress",
    name: "Archive & Compress",
    description: "Zip files and folders, optionally encrypted, or extract a .zip",
    trigger: "zip",
    icon_key: "archive",
    accent_hex: "#F59E0B",
    category: "Files",
    placeholder: "Compress the selection, or zip -p <password> [name] [path]",
    debounce_ms: 0,
};

const PASSWORD_MASK: &str = "••••••";
const PASSWORD_PROMPT: &str = "zip -p ";
const WINDOWS_ZIP_PASSWORD_MESSAGE: &str = "Encrypted ZIP on Windows needs 7-Zip. Install 7-Zip so `7z` is on PATH, or compress without a password.";

#[derive(Default)]
pub(crate) struct ArchiveCompressPlugin {
    active_dir: Mutex<Option<PathBuf>>,
    selected_files: Mutex<Vec<PathBuf>>,
    secrets: Mutex<HashMap<String, String>>,
    secret_seq: Mutex<u64>,
}

impl ArchiveCompressPlugin {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn set_active_context(&self, dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        *util::lock(&self.active_dir) = dir;
        *util::lock(&self.selected_files) = selected_files;
    }

    /// Global queries match only with a selection or an explicit path, and only
    /// when the text is actually about compression or extraction.
    pub(crate) fn matches_global_query(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() || !contains_archive_keyword(query) {
            return false;
        }
        let selected = util::lock(&self.selected_files);
        if selected.iter().any(|path| !path.as_os_str().is_empty()) {
            return true;
        }
        !parse_archive_args(query).paths.is_empty()
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let triggered = is_zip_trigger(ctx);
        let text = query_text(ctx, triggered);
        if !triggered && !self.matches_global_query(&text) {
            return Vec::new();
        }
        let parsed = parse_archive_args(&text);
        let active_dir = util::lock(&self.active_dir).clone();
        let selected = util::lock(&self.selected_files).clone();
        match resolve_targets(active_dir.as_deref(), &selected, &parsed.paths) {
            Ok(targets) => items_for(self, &parsed, &targets),
            Err(ArchiveInput::Empty) => vec![hint_item(
                "archive-compress:hint:empty",
                "Select files or provide a path",
                "Try zip ~/Documents/report, or select items and type zip",
            )],
            Err(ArchiveInput::Message(message)) => {
                vec![hint_item(
                    "archive-compress:hint:path",
                    "Cannot archive that path",
                    &message,
                )]
            }
        }
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let job = match action_id {
            "compress" => decode_compress(payload)?,
            "extract" => decode_extract(payload)?,
            "hint" => {
                return Ok(util::outcome(
                    "Type a password after -p. It stays masked.",
                    false,
                ));
            }
            other => anyhow::bail!("unsupported archive action `{other}`"),
        };
        let secret = self.lookup_secret(job.secret_id.as_deref())?;
        if job.encrypted && secret.as_deref().unwrap_or("").is_empty() {
            anyhow::bail!("password expired, run the search again");
        }
        let secret_for_job = secret.clone();
        let created = util::blocking(cancel, move || perform_job(job, secret_for_job.as_deref()))
            .await
            .ok_or_else(|| anyhow::anyhow!("cancelled"))?;
        let created = created?;
        let toast = success_toast(&created.path, created.encrypted, secret.as_deref());
        Ok(util::outcome(toast, true))
    }

    fn lookup_secret(&self, id: Option<&str>) -> anyhow::Result<Option<String>> {
        let Some(id) = id.map(str::trim).filter(|value| !value.is_empty()) else {
            return Ok(None);
        };
        util::lock(&self.secrets)
            .get(id)
            .cloned()
            .map(Some)
            .ok_or_else(|| anyhow::anyhow!("password expired, run the search again"))
    }

    fn remember_secret(&self, password: &str) -> String {
        let mut sequence = util::lock(&self.secret_seq);
        *sequence = sequence.saturating_add(1);
        let id = format!("pw-{sequence}");
        drop(sequence);
        let mut secrets = util::lock(&self.secrets);
        if secrets.len() >= 8 {
            secrets.clear();
        }
        secrets.insert(id.clone(), password.to_owned());
        id
    }
}

impl BuiltinPlugin for ArchiveCompressPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct ArchiveArgs {
    pub output_name: Option<String>,
    pub password: Option<String>,
    pub password_pending: bool,
    pub paths: Vec<PathBuf>,
}

pub(crate) fn parse_archive_args(input: &str) -> ArchiveArgs {
    let mut args = ArchiveArgs::default();
    let tokens = tokenize(input);
    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index].clone();
        if is_password_flag(&token) {
            index += 1;
            if index >= tokens.len() {
                args.password = None;
                args.password_pending = true;
            } else {
                assign_password(&mut args, &tokens[index]);
                index += 1;
            }
            continue;
        }
        if let Some(value) = token.strip_prefix("--password=") {
            assign_password(&mut args, value);
            index += 1;
            continue;
        }
        if let Some(value) = token.strip_prefix("pass:") {
            assign_password(&mut args, value);
            index += 1;
            continue;
        }
        if is_intent_keyword(&token) {
            index += 1;
            continue;
        }
        if looks_like_path(&token) {
            args.paths.push(PathBuf::from(token));
            index += 1;
            continue;
        }
        if token.starts_with('-') {
            index += 1;
            continue;
        }
        if args.output_name.is_none()
            && let Some(stem) = sanitize_stem(&strip_zip_suffix(&token))
        {
            args.output_name = Some(stem);
        }
        index += 1;
    }
    args
}

pub(crate) fn non_clobber_path(directory: &Path, stem: &str, extension: Option<&str>) -> PathBuf {
    let bare = indexed_name(directory, stem, extension, 1);
    if !path_occupied(&bare) {
        return bare;
    }
    let mut index = 2u32;
    loop {
        let candidate = indexed_name(directory, stem, extension, index);
        if !path_occupied(&candidate) || index >= 10_000 {
            return candidate;
        }
        index += 1;
    }
}

fn indexed_name(directory: &Path, stem: &str, extension: Option<&str>, index: u32) -> PathBuf {
    let base = if index <= 1 {
        stem.to_owned()
    } else {
        format!("{stem} ({index})")
    };
    match extension {
        Some(extension) => directory.join(format!("{base}.{extension}")),
        None => directory.join(base),
    }
}

fn items_for(
    plugin: &ArchiveCompressPlugin,
    parsed: &ArchiveArgs,
    targets: &[PathBuf],
) -> Vec<SearchItem> {
    if parsed.password_pending {
        return vec![hint_item(
            "archive-compress:hint:password",
            "Enter a password",
            "Continue after -p. The password is masked and never shown.",
        )];
    }
    let Some(directory) = shared_parent(targets) else {
        return vec![hint_item(
            "archive-compress:hint:parent",
            "Cannot choose a destination folder",
            "The selected items do not share a parent directory",
        )];
    };
    let label = target_label(targets);
    let stem = archive_stem(targets, parsed.output_name.as_deref());
    let archive_path = non_clobber_path(&directory, &stem, Some("zip"));
    let encrypted = parsed
        .password
        .as_deref()
        .is_some_and(|value| !value.is_empty());
    let secret_id = parsed
        .password
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(|password| plugin.remember_secret(password));
    let mut items = Vec::new();
    if let Some(archive) = single_zip(targets) {
        let folder_stem = file_stem_lossy(archive);
        let folder = non_clobber_path(&directory, &folder_stem, None);
        items.push(action_item(ActionDraft {
            id: format!("archive-compress:extract:{}", folder.display()),
            title: extract_title(archive, &folder, encrypted),
            subtitle: subtitle_for(&directory, encrypted),
            kind: ItemKind::Directory,
            badge: if encrypted { "Encrypted" } else { "Extract" },
            score: 3_000,
            path: folder.clone(),
            action_id: "extract",
            payload: encode_payload(&JobPayload {
                sources: vec![archive.display().to_string()],
                directory: directory.display().to_string(),
                stem: folder_stem,
                secret_id: secret_id.clone(),
                encrypted,
            }),
        }));
    }
    items.push(action_item(ActionDraft {
        id: format!("archive-compress:compress:{}", archive_path.display()),
        title: compress_title(&label, &archive_path, encrypted),
        subtitle: subtitle_for(&directory, encrypted),
        kind: ItemKind::File,
        badge: if encrypted { "Encrypted" } else { "ZIP" },
        score: 2_000,
        path: archive_path,
        action_id: "compress",
        payload: encode_payload(&JobPayload {
            sources: targets
                .iter()
                .map(|path| path.display().to_string())
                .collect(),
            directory: directory.display().to_string(),
            stem,
            secret_id,
            encrypted,
        }),
    }));
    if !encrypted {
        items.push(password_prompt_item());
    }
    util::sort_items(&mut items);
    items
}

struct ActionDraft {
    id: String,
    title: String,
    subtitle: String,
    kind: ItemKind,
    badge: &'static str,
    score: i64,
    path: PathBuf,
    action_id: &'static str,
    payload: String,
}

fn action_item(draft: ActionDraft) -> SearchItem {
    let path_text = draft.path.display().to_string();
    util::draft_item(ItemDraft {
        id: draft.id,
        title: draft.title,
        subtitle: draft.subtitle,
        kind: draft.kind,
        icon_key: "archive".to_owned(),
        path: Some(path_text.clone()),
        preview_text: None,
        badge: Some(draft.badge.to_owned()),
        score: draft.score,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: draft.action_id.to_owned(),
            payload: draft.payload,
        },
        secondary: vec![util::named(
            "reveal",
            "Reveal in Finder",
            "",
            ItemAction::RevealInFinder { path: path_text },
        )],
    })
}

fn password_prompt_item() -> SearchItem {
    util::draft_item(ItemDraft {
        id: "archive-compress:password".to_owned(),
        title: "Compress with Password…".to_owned(),
        subtitle: "Type a password and press Enter. It is never shown.".to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "archive".to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Password".to_owned()),
        score: 1_000,
        primary: ItemAction::CompleteQuery {
            query: PASSWORD_PROMPT.to_owned(),
        },
        secondary: Vec::new(),
    })
}

fn hint_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "archive".to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: "hint".to_owned(),
            payload: String::new(),
        },
        secondary: Vec::new(),
    })
}

fn compress_title(label: &str, archive: &Path, encrypted: bool) -> String {
    let name = file_name_lossy(archive);
    if encrypted {
        format!("Compress {label} to {name} (Encrypted)")
    } else {
        format!("Compress {label} to {name}")
    }
}

fn extract_title(archive: &Path, folder: &Path, encrypted: bool) -> String {
    let name = file_name_lossy(archive);
    if encrypted {
        format!("Extract {name} (Password)")
    } else {
        format!("Extract {name} to {}/", file_name_lossy(folder))
    }
}

fn subtitle_for(directory: &Path, encrypted: bool) -> String {
    let place = util::shorten_path(directory);
    if encrypted {
        format!("Encrypted · {PASSWORD_MASK} · {place}")
    } else {
        place
    }
}

fn success_toast(path: &Path, encrypted: bool, secret: Option<&str>) -> String {
    let name = file_name_lossy(path);
    let size = format_byte_size(path_size(path));
    let toast = if encrypted {
        format!("Created encrypted {name} ({size})")
    } else {
        format!("Created {name} ({size})")
    };
    redact(&toast, secret)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct JobPayload {
    sources: Vec<String>,
    directory: String,
    stem: String,
    secret_id: Option<String>,
    encrypted: bool,
}

#[derive(Debug, Clone)]
struct ArchiveJob {
    kind: JobKind,
    sources: Vec<PathBuf>,
    directory: PathBuf,
    stem: String,
    secret_id: Option<String>,
    encrypted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobKind {
    Compress,
    Extract,
}

struct CreatedArchive {
    path: PathBuf,
    encrypted: bool,
}

fn encode_payload(payload: &JobPayload) -> String {
    [
        payload.sources.join("\n"),
        payload.directory.clone(),
        payload.stem.clone(),
        payload.secret_id.clone().unwrap_or_default(),
        if payload.encrypted { "1" } else { "0" }.to_owned(),
    ]
    .join("\u{1f}")
}

fn decode_payload(payload: &str) -> anyhow::Result<JobPayload> {
    let mut parts = payload.split('\u{1f}');
    let sources = parts
        .next()
        .unwrap_or("")
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let directory = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("incomplete archive action"))?
        .to_owned();
    let stem = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("incomplete archive action"))?
        .to_owned();
    let secret_raw = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("incomplete archive action"))?;
    let encrypted_raw = parts
        .next()
        .ok_or_else(|| anyhow::anyhow!("incomplete archive action"))?;
    if sanitize_stem(&stem).as_deref() != Some(stem.as_str()) {
        anyhow::bail!("refusing an unsafe archive name");
    }
    Ok(JobPayload {
        sources,
        directory,
        stem,
        secret_id: if secret_raw.is_empty() {
            None
        } else {
            Some(secret_raw.to_owned())
        },
        encrypted: encrypted_raw == "1",
    })
}

fn decode_compress(payload: &str) -> anyhow::Result<ArchiveJob> {
    let payload = decode_payload(payload)?;
    if payload.sources.is_empty() {
        anyhow::bail!("nothing to compress");
    }
    Ok(ArchiveJob {
        kind: JobKind::Compress,
        sources: payload.sources.iter().map(PathBuf::from).collect(),
        directory: PathBuf::from(payload.directory),
        stem: payload.stem,
        secret_id: payload.secret_id,
        encrypted: payload.encrypted,
    })
}

fn decode_extract(payload: &str) -> anyhow::Result<ArchiveJob> {
    let payload = decode_payload(payload)?;
    if payload.sources.len() != 1 {
        anyhow::bail!("choose one .zip to extract");
    }
    Ok(ArchiveJob {
        kind: JobKind::Extract,
        sources: payload.sources.iter().map(PathBuf::from).collect(),
        directory: PathBuf::from(payload.directory),
        stem: payload.stem,
        secret_id: payload.secret_id,
        encrypted: payload.encrypted,
    })
}

fn perform_job(job: ArchiveJob, password: Option<&str>) -> anyhow::Result<CreatedArchive> {
    match job.kind {
        JobKind::Compress => perform_compress(&job, password),
        JobKind::Extract => perform_extract(&job, password),
    }
}

fn perform_compress(job: &ArchiveJob, password: Option<&str>) -> anyhow::Result<CreatedArchive> {
    if !job.directory.is_dir() {
        anyhow::bail!("destination folder does not exist");
    }
    for source in &job.sources {
        if !source.exists() {
            anyhow::bail!("path does not exist: {}", source.display());
        }
    }
    let destination = non_clobber_path(&job.directory, &job.stem, Some("zip"));
    if path_occupied(&destination) {
        anyhow::bail!("refusing to overwrite {}", file_name_lossy(&destination));
    }
    if destination_inside_source(&destination, &job.sources) {
        anyhow::bail!("refusing to place the archive inside a folder being compressed");
    }
    let relatives = relative_names(&job.directory, &job.sources)?;
    let password = password.filter(|value| !value.is_empty());
    if job.encrypted && password.is_none() {
        anyhow::bail!("password expired, run the search again");
    }
    #[cfg(windows)]
    {
        compress_on_windows(&destination, &job.directory, &relatives, password)
    }
    #[cfg(not(windows))]
    {
        let argv = zip_argv(&destination, &relatives, password);
        let output = run_tool(&tool("zip")?, &argv, Some(&job.directory), password)?;
        if !output.status.success() {
            let _ = fs::remove_file(&destination);
            return Err(tool_failure("zip", &output, password));
        }
        if !destination.is_file() {
            anyhow::bail!("zip did not create an archive");
        }
        Ok(CreatedArchive {
            path: destination,
            encrypted: password.is_some(),
        })
    }
}

fn perform_extract(job: &ArchiveJob, password: Option<&str>) -> anyhow::Result<CreatedArchive> {
    let archive = &job.sources[0];
    if !is_zip_file(archive) {
        anyhow::bail!("select a .zip file to extract");
    }
    if !job.directory.is_dir() {
        anyhow::bail!("destination folder does not exist");
    }
    let password = password.filter(|value| !value.is_empty());
    if job.encrypted && password.is_none() {
        anyhow::bail!("password expired, run the search again");
    }
    let destination = non_clobber_path(&job.directory, &job.stem, None);
    if path_occupied(&destination) || !destination.starts_with(&job.directory) {
        anyhow::bail!("refusing to overwrite {}", file_name_lossy(&destination));
    }
    fs::create_dir(&destination)
        .map_err(|_| anyhow::anyhow!("refusing to overwrite {}", file_name_lossy(&destination)))?;
    if let Err(error) = extract_archive(archive, &destination, password, job.encrypted) {
        cleanup_created(&destination);
        return Err(error);
    }
    if let Err(error) = ensure_confined(&destination) {
        cleanup_created(&destination);
        return Err(error);
    }
    Ok(CreatedArchive {
        path: destination,
        encrypted: false,
    })
}

pub(crate) fn zip_argv(
    destination: &Path,
    relatives: &[PathBuf],
    password: Option<&str>,
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-r"),
        OsString::from("-y"),
        OsString::from("-q"),
    ];
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        args.push(OsString::from("-P"));
        args.push(OsString::from(password));
    }
    args.push(destination.as_os_str().to_os_string());
    for relative in relatives {
        args.push(zip_safe_relative(relative).as_os_str().to_os_string());
    }
    for pattern in [
        "-x",
        "*.DS_Store",
        "*/.DS_Store",
        "__MACOSX/*",
        "*/__MACOSX/*",
    ] {
        args.push(OsString::from(pattern));
    }
    args
}

pub(crate) fn unzip_argv(
    archive: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Vec<OsString> {
    let mut args = vec![OsString::from("-q")];
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        args.push(OsString::from("-P"));
        args.push(OsString::from(password));
    }
    args.push(archive.as_os_str().to_os_string());
    args.push(OsString::from("-d"));
    args.push(destination.as_os_str().to_os_string());
    args
}

fn archive_entries(archive: &Path, password: Option<&str>) -> anyhow::Result<Vec<String>> {
    let argv = vec![
        OsString::from("-Z"),
        OsString::from("-1"),
        archive.as_os_str().to_os_string(),
    ];
    let output = run_tool(&tool("unzip")?, &argv, None, password)?;
    if !output.status.success() {
        return Err(tool_failure("unzip", &output, password));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .lines()
        .map(|line| line.trim_end_matches('\r').trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect())
}

pub(crate) fn entry_is_safe(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return false;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return false;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return false;
    }
    path.components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

fn ensure_confined(destination: &Path) -> anyhow::Result<()> {
    let root = destination
        .canonicalize()
        .map_err(|_| anyhow::anyhow!("extracted folder disappeared"))?;
    let mut pending = vec![destination.to_path_buf()];
    while let Some(current) = pending.pop() {
        let metadata = fs::symlink_metadata(&current)?;
        if metadata.file_type().is_symlink() {
            anyhow::bail!("refusing to keep a symlink from the archive");
        }
        if metadata.is_dir() {
            if current != destination {
                let canonical = current.canonicalize().unwrap_or(current.clone());
                if !canonical.starts_with(&root) {
                    anyhow::bail!("zip entry escaped the destination");
                }
            }
            for entry in fs::read_dir(&current)? {
                pending.push(entry?.path());
            }
        } else if metadata.is_file() {
            let canonical = current.canonicalize().unwrap_or(current.clone());
            if !canonical.starts_with(&root) {
                anyhow::bail!("zip entry escaped the destination");
            }
        }
    }
    Ok(())
}

fn run_tool(
    program: &Path,
    args: &[OsString],
    current_dir: Option<&Path>,
    secret: Option<&str>,
) -> anyhow::Result<std::process::Output> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("ZIPOPT")
        .env_remove("UNZIP");
    if let Some(directory) = current_dir {
        command.current_dir(directory);
    }
    command.output().map_err(|error| {
        let name = program
            .file_name()
            .unwrap_or(OsStr::new("archive tool"))
            .to_string_lossy();
        anyhow::anyhow!(
            "failed to run {name}: {}",
            redact(&error.to_string(), secret)
        )
    })
}

fn tool_failure(name: &str, output: &std::process::Output, secret: Option<&str>) -> anyhow::Error {
    if name == "unzip" && output.status.code() == Some(82) {
        return anyhow::anyhow!("Incorrect password");
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    if name == "7z" {
        let combined = format!("{stderr} {stdout}").to_ascii_lowercase();
        if combined.contains("wrong password") || combined.contains("can not open encrypted") {
            return anyhow::anyhow!("Incorrect password");
        }
    }
    let detail = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    let detail = redact(detail, secret);
    if detail.is_empty() {
        anyhow::anyhow!("{name} failed")
    } else {
        anyhow::anyhow!("{name} failed: {}", util::truncate_chars(&detail, 180))
    }
}

fn tool(name: &str) -> anyhow::Result<PathBuf> {
    let absolute = PathBuf::from(format!("/usr/bin/{name}"));
    if util::is_executable(&absolute) {
        return Ok(absolute);
    }
    util::find_executable(&[name], &[], &[]).ok_or_else(|| {
        anyhow::anyhow!(
            "{name} is not installed. Install it and ensure it is on PATH (Debian/Ubuntu: `sudo apt install {name}`; macOS: `brew install {name}`)."
        )
    })
}

const MAX_CENTRAL_DIR_BYTES: u64 = 16 * 1024 * 1024;
const MAX_EXTRACT_ENTRIES: usize = 50_000;
const MAX_EXTRACT_UNCOMPRESSED_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const SUSPICIOUS_RATIO_THRESHOLD: u64 = 100;
const SUSPICIOUS_UNCOMPRESSED_FLOOR: u64 = 64 * 1024 * 1024;
const ZIP_LOCAL_HEADER_MIN: u64 = 30;
const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const ZIP64_EOCD_SIGNATURE: u32 = 0x0606_4b50;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const CENTRAL_DIRECTORY_SIGNATURE: u32 = 0x0201_4b50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ZipSafetyReport {
    pub(crate) entry_count: usize,
    pub(crate) total_compressed: u64,
    pub(crate) total_uncompressed: u64,
}

struct CentralEntry {
    compressed: u64,
    uncompressed: u64,
    local_offset: u64,
}

struct CentralDirectoryLoc {
    entry_count: u64,
    cd_offset: u64,
    cd_size: u64,
    eocd_offset: u64,
}

struct ClassicEocd {
    disk_number: u16,
    cd_disk: u16,
    entries_on_disk: u16,
    total_entries: u16,
    cd_size: u32,
    cd_offset: u32,
}

/// Inspect ZIP EOCD and central-directory metadata without inflating payloads.
pub(crate) fn inspect_zip_safety(path: &Path) -> anyhow::Result<ZipSafetyReport> {
    let mut file = fs::File::open(path).map_err(|error| {
        anyhow::anyhow!("Refused to extract archive: could not read archive ({error})")
    })?;
    let file_len = file
        .metadata()
        .map_err(|error| {
            anyhow::anyhow!("Refused to extract archive: could not read archive ({error})")
        })?
        .len();
    let location = locate_central_directory(&mut file, file_len)?;
    if location.entry_count > MAX_EXTRACT_ENTRIES as u64 {
        anyhow::bail!("Refused to extract archive: entry count exceeds 50000 safety limit");
    }
    if location.cd_size > MAX_CENTRAL_DIR_BYTES {
        anyhow::bail!("Refused to extract archive: central directory exceeds 16 MiB safety limit");
    }
    let directory = read_central_directory(&mut file, file_len, &location)?;
    let entries = parse_central_directory(&directory, location.entry_count)?;
    let mut total_compressed = 0u64;
    let mut total_uncompressed = 0u64;
    for entry in &entries {
        total_compressed = total_compressed.saturating_add(entry.compressed);
        total_uncompressed = total_uncompressed.saturating_add(entry.uncompressed);
    }
    if total_uncompressed > MAX_EXTRACT_UNCOMPRESSED_BYTES {
        anyhow::bail!("Refused to extract archive: uncompressed size exceeds 2 GiB safety limit");
    }
    if declared_ratio_is_suspicious(total_uncompressed, total_compressed) {
        let ratio = compression_ratio_label(total_uncompressed, total_compressed);
        anyhow::bail!("Refused to extract archive: suspected ZIP bomb (compression ratio {ratio})");
    }
    ensure_local_offsets_safe(&entries, file_len)?;
    Ok(ZipSafetyReport {
        entry_count: entries.len(),
        total_compressed,
        total_uncompressed,
    })
}

fn declared_ratio_is_suspicious(uncompressed: u64, compressed: u64) -> bool {
    let over_floor = uncompressed > SUSPICIOUS_UNCOMPRESSED_FLOOR;
    let ratio_too_high = uncompressed > compressed.saturating_mul(SUSPICIOUS_RATIO_THRESHOLD);
    let empty_compressed = compressed == 0 && uncompressed > SUSPICIOUS_UNCOMPRESSED_FLOOR;
    over_floor && (ratio_too_high || empty_compressed)
}

fn compression_ratio_label(uncompressed: u64, compressed: u64) -> String {
    if compressed == 0 {
        return "infinite".to_owned();
    }
    let ratio = uncompressed / compressed;
    format!("{ratio}:1")
}

fn locate_central_directory(
    file: &mut fs::File,
    file_len: u64,
) -> anyhow::Result<CentralDirectoryLoc> {
    if file_len < 22 {
        anyhow::bail!("Refused to extract archive: malformed ZIP header");
    }
    let tail_len = (u64::from(u16::MAX) + 22).min(file_len);
    let tail_start = file_len - tail_len;
    let mut tail = vec![0u8; usize::try_from(tail_len).unwrap_or(0)];
    if tail.len() as u64 != tail_len {
        anyhow::bail!("Refused to extract archive: malformed ZIP header");
    }
    read_exact_at(file, tail_start, &mut tail)?;
    let eocd_rel = find_eocd_offset(&tail)?;
    let eocd_offset = tail_start + u64::try_from(eocd_rel).map_err(|_| malformed_zip())?;
    let classic = parse_classic_eocd(&tail[eocd_rel..])?;
    if classic_needs_zip64(&classic) {
        return parse_zip64_directory(file, file_len, eocd_offset);
    }
    if classic.disk_number != 0
        || classic.cd_disk != 0
        || classic.entries_on_disk != classic.total_entries
    {
        return Err(malformed_zip());
    }
    Ok(CentralDirectoryLoc {
        entry_count: u64::from(classic.total_entries),
        cd_offset: u64::from(classic.cd_offset),
        cd_size: u64::from(classic.cd_size),
        eocd_offset,
    })
}

fn classic_needs_zip64(eocd: &ClassicEocd) -> bool {
    eocd.disk_number == u16::MAX
        || eocd.cd_disk == u16::MAX
        || eocd.entries_on_disk == u16::MAX
        || eocd.total_entries == u16::MAX
        || eocd.cd_size == u32::MAX
        || eocd.cd_offset == u32::MAX
}

fn parse_classic_eocd(eocd: &[u8]) -> anyhow::Result<ClassicEocd> {
    if read_u32_at(eocd, 0)? != EOCD_SIGNATURE {
        return Err(malformed_zip());
    }
    Ok(ClassicEocd {
        disk_number: read_u16_at(eocd, 4)?,
        cd_disk: read_u16_at(eocd, 6)?,
        entries_on_disk: read_u16_at(eocd, 8)?,
        total_entries: read_u16_at(eocd, 10)?,
        cd_size: read_u32_at(eocd, 12)?,
        cd_offset: read_u32_at(eocd, 16)?,
    })
}

fn parse_zip64_directory(
    file: &mut fs::File,
    file_len: u64,
    eocd_offset: u64,
) -> anyhow::Result<CentralDirectoryLoc> {
    if eocd_offset < 20 {
        return Err(malformed_zip());
    }
    let mut locator = [0u8; 20];
    read_exact_at(file, eocd_offset - 20, &mut locator)?;
    if read_u32_at(&locator, 0)? != ZIP64_LOCATOR_SIGNATURE {
        return Err(malformed_zip());
    }
    let zip64_offset = read_u64_at(&locator, 8)?;
    let mut header = [0u8; 56];
    read_exact_at(file, zip64_offset, &mut header)?;
    if read_u32_at(&header, 0)? != ZIP64_EOCD_SIGNATURE {
        return Err(malformed_zip());
    }
    let record_size = read_u64_at(&header, 4)?;
    if record_size < 44 {
        return Err(malformed_zip());
    }
    let record_end = zip64_offset
        .checked_add(12)
        .and_then(|value| value.checked_add(record_size))
        .ok_or_else(malformed_zip)?;
    if record_end > file_len || read_u32_at(&header, 16)? != 0 || read_u32_at(&header, 20)? != 0 {
        return Err(malformed_zip());
    }
    let entries_on_disk = read_u64_at(&header, 24)?;
    let total_entries = read_u64_at(&header, 32)?;
    if entries_on_disk != total_entries {
        return Err(malformed_zip());
    }
    Ok(CentralDirectoryLoc {
        entry_count: total_entries,
        cd_offset: read_u64_at(&header, 48)?,
        cd_size: read_u64_at(&header, 40)?,
        eocd_offset,
    })
}

fn read_central_directory(
    file: &mut fs::File,
    file_len: u64,
    location: &CentralDirectoryLoc,
) -> anyhow::Result<Vec<u8>> {
    let cd_end = location
        .cd_offset
        .checked_add(location.cd_size)
        .ok_or_else(malformed_zip)?;
    if cd_end > file_len {
        return Err(malformed_zip());
    }
    let eocd_fixed_end = location
        .eocd_offset
        .checked_add(22)
        .ok_or_else(malformed_zip)?;
    if location.cd_offset < eocd_fixed_end && cd_end > location.eocd_offset {
        return Err(malformed_zip());
    }
    let len = usize::try_from(location.cd_size).map_err(|_| malformed_zip())?;
    let mut buffer = vec![0u8; len];
    if !buffer.is_empty() {
        read_exact_at(file, location.cd_offset, &mut buffer)?;
    }
    Ok(buffer)
}

fn parse_central_directory(directory: &[u8], expected: u64) -> anyhow::Result<Vec<CentralEntry>> {
    let mut cursor = 0usize;
    let mut entries = Vec::new();
    while u64::try_from(entries.len()).unwrap_or(u64::MAX) < expected {
        if cursor
            .checked_add(46)
            .is_none_or(|end| end > directory.len())
        {
            return Err(malformed_zip());
        }
        if read_u32_at(directory, cursor)? != CENTRAL_DIRECTORY_SIGNATURE {
            return Err(malformed_zip());
        }
        let mut compressed = u64::from(read_u32_at(directory, cursor + 20)?);
        let mut uncompressed = u64::from(read_u32_at(directory, cursor + 24)?);
        let name_len = usize::from(read_u16_at(directory, cursor + 28)?);
        let extra_len = usize::from(read_u16_at(directory, cursor + 30)?);
        let comment_len = usize::from(read_u16_at(directory, cursor + 32)?);
        let disk_start = read_u16_at(directory, cursor + 34)?;
        let mut local_offset = u64::from(read_u32_at(directory, cursor + 42)?);
        let name_end = cursor
            .checked_add(46)
            .and_then(|value| value.checked_add(name_len))
            .ok_or_else(malformed_zip)?;
        let extra_end = name_end.checked_add(extra_len).ok_or_else(malformed_zip)?;
        let entry_end = extra_end
            .checked_add(comment_len)
            .ok_or_else(malformed_zip)?;
        if entry_end > directory.len() {
            return Err(malformed_zip());
        }
        let version_made_by = read_u16_at(directory, cursor + 4)?;
        let external_attrs = read_u32_at(directory, cursor + 38)?;
        if version_made_by >> 8 == 3 {
            let file_type = (external_attrs >> 16) & 0o170000;
            if file_type == 0o120000
                || (file_type != 0 && file_type != 0o100000 && file_type != 0o040000)
            {
                anyhow::bail!("Refused to extract archive: symlink or special file");
            }
        }
        let name = &directory[cursor + 46..name_end];
        if unsafe_zip_path(name) {
            anyhow::bail!("Refused to extract archive: unsafe path entry (Zip-Slip)");
        }
        let extra = &directory[name_end..extra_end];
        if compressed == u64::from(u32::MAX)
            || uncompressed == u64::from(u32::MAX)
            || local_offset == u64::from(u32::MAX)
            || disk_start == u16::MAX
        {
            apply_zip64_extra(
                extra,
                &mut compressed,
                &mut uncompressed,
                &mut local_offset,
                disk_start,
            )?;
        }
        entries.push(CentralEntry {
            compressed,
            uncompressed,
            local_offset,
        });
        if entries.len() > MAX_EXTRACT_ENTRIES {
            anyhow::bail!("Refused to extract archive: entry count exceeds 50000 safety limit");
        }
        cursor = entry_end;
    }
    if cursor != directory.len() {
        return Err(malformed_zip());
    }
    Ok(entries)
}

fn apply_zip64_extra(
    extra: &[u8],
    compressed: &mut u64,
    uncompressed: &mut u64,
    local_offset: &mut u64,
    disk_start: u16,
) -> anyhow::Result<()> {
    let mut index = 0usize;
    while index + 4 <= extra.len() {
        let id = read_u16_at(extra, index)?;
        let size = usize::from(read_u16_at(extra, index + 2)?);
        let data_start = index + 4;
        let data_end = data_start.checked_add(size).ok_or_else(malformed_zip)?;
        if data_end > extra.len() {
            return Err(malformed_zip());
        }
        if id == 0x0001 {
            let data = &extra[data_start..data_end];
            let mut pos = 0usize;
            if *uncompressed == u64::from(u32::MAX) {
                *uncompressed = read_u64_at(data, pos)?;
                pos += 8;
            }
            if *compressed == u64::from(u32::MAX) {
                *compressed = read_u64_at(data, pos)?;
                pos += 8;
            }
            if *local_offset == u64::from(u32::MAX) {
                *local_offset = read_u64_at(data, pos)?;
                pos += 8;
            }
            if disk_start == u16::MAX {
                let disk = read_u32_at(data, pos)?;
                if disk != 0 {
                    return Err(malformed_zip());
                }
            }
            return Ok(());
        }
        index = data_end;
    }
    Err(malformed_zip())
}

fn unsafe_zip_path(name: &[u8]) -> bool {
    if name.is_empty() || name.contains(&0) {
        return true;
    }
    if name[0] == b'/' || name[0] == b'\\' {
        return true;
    }
    if name.len() >= 2 && name[0].is_ascii_alphabetic() && name[1] == b':' {
        return true;
    }
    let mut start = 0usize;
    for (index, byte) in name.iter().copied().enumerate() {
        if byte == b'/' || byte == b'\\' {
            if &name[start..index] == b".." {
                return true;
            }
            start = index + 1;
        }
    }
    &name[start..] == b".."
}

fn ensure_local_offsets_safe(entries: &[CentralEntry], file_len: u64) -> anyhow::Result<()> {
    let mut spans = Vec::with_capacity(entries.len());
    for entry in entries {
        let end = entry
            .local_offset
            .checked_add(ZIP_LOCAL_HEADER_MIN)
            .and_then(|value| value.checked_add(entry.compressed))
            .ok_or_else(corrupt_offsets)?;
        if entry.local_offset >= file_len || end > file_len {
            return Err(corrupt_offsets());
        }
        spans.push((entry.local_offset, end));
    }
    spans.sort_by_key(|span| (span.0, span.1));
    for pair in spans.windows(2) {
        if pair[1].0 < pair[0].1 {
            return Err(corrupt_offsets());
        }
    }
    Ok(())
}

fn find_eocd_offset(tail: &[u8]) -> anyhow::Result<usize> {
    if tail.len() < 22 {
        return Err(malformed_zip());
    }
    let mut index = tail.len() - 22;
    loop {
        if tail[index] == 0x50
            && tail[index + 1] == 0x4b
            && tail[index + 2] == 0x05
            && tail[index + 3] == 0x06
        {
            let comment_len = usize::from(u16::from_le_bytes([tail[index + 20], tail[index + 21]]));
            if index.checked_add(22 + comment_len) == Some(tail.len()) {
                return Ok(index);
            }
        }
        if index == 0 {
            break;
        }
        index -= 1;
    }
    Err(malformed_zip())
}

fn read_exact_at(file: &mut fs::File, offset: u64, buffer: &mut [u8]) -> anyhow::Result<()> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| malformed_zip())?;
    file.read_exact(buffer).map_err(|_| malformed_zip())?;
    Ok(())
}

fn read_u16_at(buffer: &[u8], offset: usize) -> anyhow::Result<u16> {
    let bytes = buffer.get(offset..offset + 2).ok_or_else(malformed_zip)?;
    let mut array = [0u8; 2];
    array.copy_from_slice(bytes);
    Ok(u16::from_le_bytes(array))
}

fn read_u32_at(buffer: &[u8], offset: usize) -> anyhow::Result<u32> {
    let bytes = buffer.get(offset..offset + 4).ok_or_else(malformed_zip)?;
    let mut array = [0u8; 4];
    array.copy_from_slice(bytes);
    Ok(u32::from_le_bytes(array))
}

fn read_u64_at(buffer: &[u8], offset: usize) -> anyhow::Result<u64> {
    let bytes = buffer.get(offset..offset + 8).ok_or_else(malformed_zip)?;
    let mut array = [0u8; 8];
    array.copy_from_slice(bytes);
    Ok(u64::from_le_bytes(array))
}

fn malformed_zip() -> anyhow::Error {
    anyhow::anyhow!("Refused to extract archive: malformed ZIP header")
}

fn corrupt_offsets() -> anyhow::Error {
    anyhow::anyhow!("Refused to extract archive: overlapping or corrupt local header offsets")
}

fn extract_archive(
    archive: &Path,
    destination: &Path,
    password: Option<&str>,
    encrypted: bool,
) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        extract_on_windows(archive, destination, password, encrypted)
    }
    #[cfg(not(windows))]
    {
        let _ = encrypted;
        inspect_zip_safety(archive)?;
        let entries = archive_entries(archive, password)?;
        ensure_entries_safe(&entries, password)?;
        let argv = unzip_argv(archive, destination, password);
        let output = run_tool(&tool("unzip")?, &argv, None, password)?;
        if !output.status.success() {
            return Err(tool_failure("unzip", &output, password));
        }
        Ok(())
    }
}

fn ensure_entries_safe(entries: &[String], password: Option<&str>) -> anyhow::Result<()> {
    if entries.is_empty() {
        anyhow::bail!("the archive is empty");
    }
    if let Some(entry) = entries.iter().find(|entry| !entry_is_safe(entry)) {
        anyhow::bail!(
            "refusing to extract an unsafe path ({})",
            redact(entry, password)
        );
    }
    Ok(())
}

pub(crate) fn windows_tar_compress_args(
    destination: &Path,
    directory: &Path,
    relatives: &[PathBuf],
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--force-local"),
        OsString::from("-a"),
        OsString::from("-c"),
        OsString::from("-f"),
        destination.as_os_str().to_os_string(),
        OsString::from("-C"),
        directory.as_os_str().to_os_string(),
    ];
    args.push(OsString::from("--"));
    for relative in relatives {
        args.push(option_safe_relative(relative));
    }
    args
}

pub(crate) fn windows_tar_extract_args(archive: &Path, destination: &Path) -> Vec<OsString> {
    vec![
        OsString::from("--force-local"),
        OsString::from("-x"),
        OsString::from("-f"),
        archive.as_os_str().to_os_string(),
        OsString::from("-C"),
        destination.as_os_str().to_os_string(),
    ]
}

pub(crate) fn windows_tar_list_args(archive: &Path) -> Vec<OsString> {
    vec![
        OsString::from("--force-local"),
        OsString::from("-t"),
        OsString::from("-f"),
        archive.as_os_str().to_os_string(),
    ]
}

pub(crate) fn seven_zip_compress_args(
    destination: &Path,
    relatives: &[PathBuf],
    password: Option<&str>,
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("a"),
        OsString::from("-tzip"),
        OsString::from("-mem=AES256"),
        OsString::from("-y"),
    ];
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        args.push(OsString::from(format!("-p{password}")));
    }
    args.push(destination.as_os_str().to_os_string());
    args.push(OsString::from("--"));
    for relative in relatives {
        args.push(option_safe_relative(relative));
    }
    args
}

fn option_safe_relative(path: &Path) -> OsString {
    let mut safe = OsString::from("./");
    safe.push(path.as_os_str());
    safe
}

pub(crate) fn seven_zip_extract_args(
    archive: &Path,
    destination: &Path,
    password: Option<&str>,
) -> Vec<OsString> {
    let mut args = vec![OsString::from("x"), OsString::from("-y")];
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        args.push(OsString::from(format!("-p{password}")));
    }
    args.push(OsString::from(format!("-o{}", destination.display())));
    args.push(archive.as_os_str().to_os_string());
    args
}

pub(crate) fn seven_zip_list_args(archive: &Path, password: Option<&str>) -> Vec<OsString> {
    let mut args = vec![OsString::from("l"), OsString::from("-slt")];
    if let Some(password) = password.filter(|value| !value.is_empty()) {
        args.push(OsString::from(format!("-p{password}")));
    }
    args.push(archive.as_os_str().to_os_string());
    args
}

pub(crate) fn parse_7z_slt_paths(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("Path = "))
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .skip(1)
        .collect()
}

pub(crate) fn powershell_compress_script(destination: &Path, sources: &[PathBuf]) -> String {
    let paths = sources
        .iter()
        .map(|path| quote_powershell(&path.display().to_string()))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Compress-Archive -LiteralPath @({paths}) -DestinationPath {}",
        quote_powershell(&destination.display().to_string())
    )
}

pub(crate) fn powershell_extract_script(archive: &Path, destination: &Path) -> String {
    format!(
        "Expand-Archive -LiteralPath {} -DestinationPath {}",
        quote_powershell(&archive.display().to_string()),
        quote_powershell(&destination.display().to_string())
    )
}

pub(crate) fn powershell_command_args(script: &str) -> Vec<OsString> {
    ["-NoProfile", "-NonInteractive", "-Command", script]
        .into_iter()
        .map(OsString::from)
        .collect()
}

fn quote_powershell(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn output_lines(output: &std::process::Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| line.trim_end_matches('\r').trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

#[cfg(windows)]
fn find_windows_tar() -> Option<PathBuf> {
    util::find_executable(
        &["tar"],
        &[],
        &[PathBuf::from(r"C:\Windows\System32\tar.exe")],
    )
}

#[cfg(windows)]
fn find_powershell() -> Option<PathBuf> {
    util::find_executable(
        &["powershell"],
        &[],
        &[PathBuf::from(
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        )],
    )
}

#[cfg(windows)]
fn find_7z() -> Option<PathBuf> {
    util::find_executable(
        &["7z", "7za", "7zz"],
        &[],
        &[
            PathBuf::from(r"C:\Program Files\7-Zip\7z.exe"),
            PathBuf::from(r"C:\Program Files (x86)\7-Zip\7z.exe"),
        ],
    )
}

#[cfg(windows)]
fn compress_on_windows(
    destination: &Path,
    directory: &Path,
    relatives: &[PathBuf],
    password: Option<&str>,
) -> anyhow::Result<CreatedArchive> {
    let encrypted = password.is_some();
    let run_result = (|| -> anyhow::Result<()> {
        if encrypted {
            let Some(seven) = find_7z() else {
                anyhow::bail!(WINDOWS_ZIP_PASSWORD_MESSAGE);
            };
            let args = seven_zip_compress_args(destination, relatives, password);
            let output = run_tool(&seven, &args, Some(directory), password)?;
            if !output.status.success() {
                return Err(tool_failure("7z", &output, password));
            }
            return Ok(());
        }
        if let Some(tar) = find_windows_tar() {
            let args = windows_tar_compress_args(destination, directory, relatives);
            let output = run_tool(&tar, &args, None, None)?;
            if !output.status.success() {
                return Err(tool_failure("tar", &output, None));
            }
            return Ok(());
        }
        let Some(powershell) = find_powershell() else {
            anyhow::bail!(
                "Could not find tar.exe or PowerShell. Windows ZIP needs tar.exe or Compress-Archive."
            );
        };
        let sources = relatives
            .iter()
            .map(|relative| directory.join(relative))
            .collect::<Vec<_>>();
        let script = powershell_compress_script(destination, &sources);
        let output = run_tool(&powershell, &powershell_command_args(&script), None, None)?;
        if !output.status.success() {
            return Err(tool_failure("powershell", &output, None));
        }
        Ok(())
    })();
    if let Err(error) = run_result {
        let _ = fs::remove_file(destination);
        return Err(error);
    }
    if !destination.is_file() {
        anyhow::bail!("archive tool did not create an archive");
    }
    Ok(CreatedArchive {
        path: destination.to_path_buf(),
        encrypted,
    })
}

#[cfg(windows)]
fn extract_on_windows(
    archive: &Path,
    destination: &Path,
    password: Option<&str>,
    encrypted: bool,
) -> anyhow::Result<()> {
    inspect_zip_safety(archive)?;
    if encrypted || password.is_some() {
        let Some(seven) = find_7z() else {
            anyhow::bail!(WINDOWS_ZIP_PASSWORD_MESSAGE);
        };
        let listed = run_tool(
            &seven,
            &seven_zip_list_args(archive, password),
            None,
            password,
        )?;
        if !listed.status.success() {
            return Err(tool_failure("7z", &listed, password));
        }
        let text = String::from_utf8_lossy(&listed.stdout);
        ensure_entries_safe(&parse_7z_slt_paths(&text), password)?;
        let output = run_tool(
            &seven,
            &seven_zip_extract_args(archive, destination, password),
            None,
            password,
        )?;
        if !output.status.success() {
            return Err(tool_failure("7z", &output, password));
        }
        return Ok(());
    }
    if let Some(tar) = find_windows_tar() {
        let listed = run_tool(&tar, &windows_tar_list_args(archive), None, None)?;
        if !listed.status.success() {
            return Err(tool_failure("tar", &listed, None));
        }
        ensure_entries_safe(&output_lines(&listed), None)?;
        let output = run_tool(
            &tar,
            &windows_tar_extract_args(archive, destination),
            None,
            None,
        )?;
        if !output.status.success() {
            return Err(tool_failure("tar", &output, None));
        }
        return Ok(());
    }
    let Some(powershell) = find_powershell() else {
        anyhow::bail!(
            "Could not find tar.exe or PowerShell. Windows ZIP extraction needs tar.exe or Expand-Archive."
        );
    };
    let script = powershell_extract_script(archive, destination);
    let output = run_tool(&powershell, &powershell_command_args(&script), None, None)?;
    if !output.status.success() {
        return Err(tool_failure("powershell", &output, None));
    }
    Ok(())
}

fn cleanup_created(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

enum ArchiveInput {
    Empty,
    Message(String),
}

fn resolve_targets(
    active_dir: Option<&Path>,
    selected: &[PathBuf],
    explicit: &[PathBuf],
) -> Result<Vec<PathBuf>, ArchiveInput> {
    let chosen: Vec<PathBuf> = if !explicit.is_empty() {
        explicit.to_vec()
    } else {
        let selected: Vec<PathBuf> = selected
            .iter()
            .filter(|path| !path.as_os_str().is_empty())
            .cloned()
            .collect();
        if !selected.is_empty() {
            selected
        } else if let Some(directory) = active_dir {
            vec![directory.to_path_buf()]
        } else {
            Vec::new()
        }
    };
    if chosen.is_empty() {
        return Err(ArchiveInput::Empty);
    }
    let mut resolved = Vec::new();
    for path in chosen {
        let absolute = absolute_path(&path, active_dir);
        if !absolute.exists() {
            return Err(ArchiveInput::Message(format!(
                "{} does not exist",
                absolute.display()
            )));
        }
        let canonical = absolute.canonicalize().unwrap_or(absolute);
        if !resolved.contains(&canonical) {
            resolved.push(canonical);
        }
    }
    Ok(resolved)
}

fn absolute_path(path: &Path, active_dir: Option<&Path>) -> PathBuf {
    let expanded = expand_user_path(path);
    if expanded.is_absolute() {
        return expanded;
    }
    if let Some(base) = active_dir.filter(|directory| directory.is_dir()) {
        return base.join(expanded);
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(expanded)
}

pub(crate) fn expand_user_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        return dirs::home_dir().unwrap_or_else(|| path.to_path_buf());
    }
    if let Some(rest) = text.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    path.to_path_buf()
}

fn shared_parent(paths: &[PathBuf]) -> Option<PathBuf> {
    let parents = paths
        .iter()
        .map(|path| path.parent())
        .collect::<Option<Vec<_>>>()?;
    let mut common: Vec<OsString> = parents
        .first()?
        .components()
        .map(|component| component.as_os_str().to_os_string())
        .collect();
    for parent in parents.iter().skip(1) {
        let components: Vec<OsString> = parent
            .components()
            .map(|component| component.as_os_str().to_os_string())
            .collect();
        let matched = common
            .iter()
            .zip(&components)
            .take_while(|(left, right)| left == right)
            .count();
        common.truncate(matched);
    }
    if common.is_empty() {
        return None;
    }
    Some(path_from_components(&common))
}

fn path_from_components(components: &[OsString]) -> PathBuf {
    let mut path = PathBuf::new();
    for component in components {
        path.push(component);
    }
    path
}

fn relative_names(parent: &Path, sources: &[PathBuf]) -> anyhow::Result<Vec<PathBuf>> {
    let mut names = Vec::with_capacity(sources.len());
    for source in sources {
        let relative = source
            .strip_prefix(parent)
            .map_err(|_| anyhow::anyhow!("source is outside {}", parent.display()))?;
        if relative.as_os_str().is_empty()
            || relative.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            anyhow::bail!("refusing to archive an unsafe relative path");
        }
        names.push(relative.to_path_buf());
    }
    Ok(names)
}

fn zip_safe_relative(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text.starts_with('-') {
        Path::new(".").join(path)
    } else {
        path.to_path_buf()
    }
}

fn destination_inside_source(destination: &Path, sources: &[PathBuf]) -> bool {
    sources
        .iter()
        .any(|source| source.is_dir() && destination.starts_with(source) && destination != source)
}

fn target_label(paths: &[PathBuf]) -> String {
    if paths.len() == 1 {
        file_name_lossy(&paths[0])
    } else {
        format!("{} items", paths.len())
    }
}

fn archive_stem(paths: &[PathBuf], output_name: Option<&str>) -> String {
    if let Some(name) = output_name.and_then(sanitize_stem) {
        return name;
    }
    if paths.len() == 1 {
        return file_stem_lossy(&paths[0]);
    }
    "Archive".to_owned()
}

fn single_zip(paths: &[PathBuf]) -> Option<&Path> {
    if paths.len() == 1 && is_zip_file(&paths[0]) {
        Some(&paths[0])
    } else {
        None
    }
}

fn is_zip_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
}

fn file_stem_lossy(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| sanitize_stem(stem).is_some())
        .unwrap_or_else(|| "Archive".to_owned())
}

fn file_name_lossy(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn sanitize_stem(stem: &str) -> Option<String> {
    let stem = stem.trim();
    if stem.is_empty()
        || stem == "."
        || stem == ".."
        || stem.contains('/')
        || stem.contains('\\')
        || stem.contains('\0')
    {
        None
    } else {
        Some(stem.to_owned())
    }
}

fn strip_zip_suffix(name: &str) -> String {
    if name.len() >= 4 && name[name.len() - 4..].eq_ignore_ascii_case(".zip") {
        name[..name.len() - 4].to_owned()
    } else {
        name.to_owned()
    }
}

fn tokenize(input: &str) -> Vec<String> {
    input.split_whitespace().map(str::to_owned).collect()
}

fn is_password_flag(token: &str) -> bool {
    matches!(token, "-p" | "--password" | "密码")
}

fn assign_password(args: &mut ArchiveArgs, value: &str) {
    if value.is_empty() {
        args.password = None;
        args.password_pending = true;
    } else {
        args.password = Some(value.to_owned());
        args.password_pending = false;
    }
}

fn is_intent_keyword(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "compress"
            | "archive"
            | "unzip"
            | "extract"
            | "zip"
            | "压缩"
            | "打包"
            | "加密压缩"
            | "解压"
    ) || token == "压缩"
        || token == "打包"
        || token == "加密压缩"
        || token == "解压"
}

fn looks_like_path(token: &str) -> bool {
    token.starts_with('/')
        || token.starts_with("~/")
        || token == "~"
        || token.starts_with("./")
        || token.starts_with("../")
        || token.contains('/')
        || token.contains('\\')
}

pub(crate) fn contains_archive_keyword(query: &str) -> bool {
    const CHINESE: &[&str] = &["加密压缩", "压缩", "打包", "解压"];
    if CHINESE.iter().any(|keyword| query.contains(keyword)) {
        return true;
    }
    const ENGLISH: &[&str] = &["compress", "archive", "unzip", "extract", "zip"];
    let lower = query.to_ascii_lowercase();
    let mut word = String::new();
    for character in lower.chars() {
        if character.is_ascii_alphanumeric() {
            word.push(character);
            continue;
        }
        if english_keyword(&word, ENGLISH) {
            return true;
        }
        word.clear();
    }
    english_keyword(&word, ENGLISH)
}

fn english_keyword(word: &str, keywords: &[&str]) -> bool {
    !word.is_empty() && keywords.contains(&word)
}

fn is_zip_trigger(ctx: &QueryContext) -> bool {
    util::normalized_trigger(ctx).is_some_and(|trigger| trigger.eq_ignore_ascii_case(META.trigger))
}

fn query_text(ctx: &QueryContext, triggered: bool) -> String {
    if triggered {
        return util::search_text(ctx).to_owned();
    }
    let raw = ctx.raw_query.trim();
    if raw.is_empty() {
        util::search_text(ctx).to_owned()
    } else {
        raw.to_owned()
    }
}

pub(crate) fn redact(text: &str, secret: Option<&str>) -> String {
    match secret.map(str::trim).filter(|value| !value.is_empty()) {
        Some(secret) => text.replace(secret, PASSWORD_MASK),
        None => text.to_owned(),
    }
}

fn path_occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn path_size(path: &Path) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if metadata.file_type().is_symlink() {
        return 0;
    }
    if metadata.is_file() {
        return metadata.len();
    }
    if !metadata.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    let mut pending = vec![path.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(metadata) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            } else if metadata.is_dir() {
                pending.push(entry.path());
            }
        }
    }
    total
}

pub(crate) fn format_byte_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * 1024 * 1024;
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::BuiltinPlugin;
    use spark_core::ItemAction;

    fn ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: match trigger {
                Some(trigger) if terms.is_empty() => trigger.to_owned(),
                Some(trigger) => format!("{trigger} {terms}"),
                None => terms.to_owned(),
            },
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 20,
        }
    }

    fn sample_password() -> &'static str {
        "{{PASSWORD_ejevfdgr}}"
    }

    fn titles(items: &[SearchItem]) -> Vec<&str> {
        items.iter().map(|item| item.title.as_str()).collect()
    }

    fn execute_payload(item: &SearchItem) -> (&str, &str) {
        match &item.primary_action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                assert_eq!(plugin_id, "archive-compress");
                (action_id.as_str(), payload.as_str())
            }
            other => panic!("expected execute action, got {other:?}"),
        }
    }

    fn assert_secret_hidden(text: &str, secret: &str) {
        assert!(!text.contains(secret), "{text}");
    }

    fn tree(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
        let mut files = std::collections::BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(current) = pending.pop() {
            let metadata = fs::symlink_metadata(&current).unwrap();
            if metadata.is_dir() {
                for entry in fs::read_dir(&current).unwrap() {
                    pending.push(entry.unwrap().path());
                }
            } else if metadata.is_file() {
                let relative = current.strip_prefix(root).unwrap().to_path_buf();
                files.insert(relative, fs::read(&current).unwrap());
            }
        }
        files
    }

    #[test]
    fn metadata_matches_the_archive_plugin_contract() {
        assert_eq!(META.id, "archive-compress");
        assert_eq!(META.name, "Archive & Compress");
        assert_eq!(META.trigger, "zip");
        assert_eq!(META.icon_key, "archive");
        assert_eq!(META.accent_hex, "#F59E0B");
        assert_eq!(META.debounce_ms, 0);
        let plugin = ArchiveCompressPlugin::new();
        assert_eq!(plugin.meta().id, "archive-compress");
    }

    #[test]
    fn parses_names_paths_and_masks_passwords() {
        let empty = parse_archive_args("");
        assert_eq!(empty, ArchiveArgs::default());

        let short = parse_archive_args("-p secret");
        assert_eq!(short.password.as_deref(), Some("secret"));
        assert!(!short.password_pending);
        assert!(short.output_name.is_none());

        let long = parse_archive_args("--password secret");
        assert_eq!(long.password.as_deref(), Some("secret"));

        let named = parse_archive_args("my-backup -p s3cr3t");
        assert_eq!(named.output_name.as_deref(), Some("my-backup"));
        assert_eq!(named.password.as_deref(), Some("s3cr3t"));
        assert!(named.paths.is_empty());

        let path = parse_archive_args("~/foo.txt");
        assert_eq!(path.paths, vec![PathBuf::from("~/foo.txt")]);
        assert!(path.password.is_none());
        let expanded = expand_user_path(&path.paths[0]);
        assert!(expanded.ends_with("foo.txt"));
        assert!(expanded.is_absolute());

        let secret = sample_password();
        let chinese = parse_archive_args(&format!("密码 {secret}"));
        assert_eq!(chinese.password.as_deref(), Some(secret));
        let masked = redact(&format!("password {secret}"), chinese.password.as_deref());
        assert_eq!(masked, format!("password {PASSWORD_MASK}"));
        assert_secret_hidden(&masked, secret);
        assert_eq!(PASSWORD_MASK, "••••••");

        let inline = parse_archive_args("pass:hidden");
        assert_eq!(inline.password.as_deref(), Some("hidden"));
        let release = parse_archive_args("release -p secret123");
        assert_eq!(release.output_name.as_deref(), Some("release"));
        assert_eq!(release.password.as_deref(), Some("secret123"));
        assert!(parse_archive_args("-p").password_pending);
    }

    #[test]
    fn destination_names_increment_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let first = non_clobber_path(dir.path(), "report", Some("zip"));
        assert_eq!(first.file_name().unwrap(), "report.zip");
        fs::write(&first, b"keep").unwrap();
        let second = non_clobber_path(dir.path(), "report", Some("zip"));
        assert_eq!(second.file_name().unwrap(), "report (2).zip");
        fs::write(&second, b"keep").unwrap();
        let third = non_clobber_path(dir.path(), "report", Some("zip"));
        assert_eq!(third.file_name().unwrap(), "report (3).zip");
        assert_eq!(fs::read(&first).unwrap(), b"keep");

        let folder = non_clobber_path(dir.path(), "report", None);
        assert_eq!(folder.file_name().unwrap(), "report");
        fs::create_dir(&folder).unwrap();
        let next_folder = non_clobber_path(dir.path(), "report", None);
        assert_eq!(next_folder.file_name().unwrap(), "report (2)");
    }

    #[test]
    fn global_query_requires_context_and_a_keyword() {
        let plugin = ArchiveCompressPlugin::new();
        for unrelated in [
            "",
            "hello",
            "kill chrome",
            "calculator",
            "password manager",
            "zipper",
        ] {
            assert!(!plugin.matches_global_query(unrelated), "{unrelated}");
        }
        assert!(!plugin.matches_global_query("压缩"));
        assert!(!plugin.matches_global_query("unzip"));
        assert!(plugin.matches_global_query("压缩 ~/Documents/report"));
        assert!(plugin.matches_global_query("zip /tmp/a.txt"));
        plugin.set_active_context(
            Some(PathBuf::from("/tmp")),
            vec![PathBuf::from("/tmp/a.txt")],
        );
        for keyword in [
            "压缩",
            "打包",
            "加密压缩",
            "解压",
            "compress",
            "archive",
            "unzip",
            "extract",
            "zip",
            "ZIP this",
        ] {
            assert!(plugin.matches_global_query(keyword), "{keyword}");
        }
        assert!(!plugin.matches_global_query("open safari"));
        assert!(!contains_archive_keyword("archived files"));
    }

    #[test]
    fn zip_arguments_stay_out_of_the_shell() {
        let args = zip_argv(
            Path::new("/tmp/out.zip"),
            &[PathBuf::from("a.txt"), PathBuf::from("项目")],
            Some("a;touch pwned"),
        );
        let rendered: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(&rendered[..3], &["-r", "-y", "-q"]);
        assert!(rendered.contains(&"-P".to_owned()));
        assert!(rendered.contains(&"a;touch pwned".to_owned()));
        assert!(rendered.contains(&"/tmp/out.zip".to_owned()));
        assert!(rendered.contains(&"a.txt".to_owned()));
        assert!(rendered.contains(&"-x".to_owned()));
        assert!(rendered.contains(&"*.DS_Store".to_owned()));
        assert!(rendered.contains(&"__MACOSX/*".to_owned()));
        assert!(
            !rendered
                .iter()
                .any(|arg| arg.contains("sh -c") || arg == "bash")
        );
        assert!(!entry_is_safe("../evil.txt"));
        assert!(!entry_is_safe("/tmp/evil.txt"));
        assert!(entry_is_safe("project/子目录/说明.txt"));
        assert_eq!(format_byte_size(1_468_006), "1.4 MB");
        assert_eq!(format_byte_size(512), "512 B");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn compresses_and_extracts_files_folders_and_encrypted_archives() {
        let zip = tool("zip").expect("zip");
        let unzip = tool("unzip").expect("unzip");
        let root = tempfile::tempdir().unwrap();
        let root_path = root.path().canonicalize().unwrap();

        let single = root_path.join("report.pdf");
        fs::write(&single, b"pdf-bytes").unwrap();
        let plugin = ArchiveCompressPlugin::new();
        plugin.set_active_context(Some(root_path.clone()), vec![single.clone()]);
        let items = plugin
            .run_query(&ctx(Some("zip"), ""), &CancellationToken::new())
            .await;
        assert_eq!(
            titles(&items),
            vec![
                "Compress report.pdf to report.zip",
                "Compress with Password…"
            ]
        );
        match &items[1].primary_action {
            ItemAction::CompleteQuery { query } => assert_eq!(query, "zip -p "),
            other => panic!("expected password prompt, got {other:?}"),
        }
        assert!(
            items[0]
                .secondary_actions
                .iter()
                .any(|action| action.label == "Reveal in Finder")
        );
        let (action, payload) = execute_payload(&items[0]);
        let outcome = plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap();
        let archive = root_path.join("report.zip");
        assert!(archive.is_file());
        let toast = outcome.toast.unwrap();
        assert_eq!(
            toast,
            format!(
                "Created report.zip ({})",
                format_byte_size(fs::metadata(&archive).unwrap().len())
            )
        );
        let plain_out = root_path.join("plain-out");
        fs::create_dir(&plain_out).unwrap();
        let status = Command::new(&unzip)
            .args([
                "-q",
                archive.to_str().unwrap(),
                "-d",
                plain_out.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(
            fs::read(plain_out.join("report.pdf")).unwrap(),
            b"pdf-bytes"
        );
        let listing = Command::new(&unzip)
            .args(["-Z", "-1", archive.to_str().unwrap()])
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&listing.stdout);
        assert!(listed.lines().any(|line| line == "report.pdf"));
        assert!(listed.lines().all(|line| !line.starts_with('/')));

        fs::write(&archive, b"original").unwrap();
        let again = plugin
            .run_query(&ctx(Some("zip"), ""), &CancellationToken::new())
            .await;
        assert_eq!(again[0].title, "Compress report.pdf to report (2).zip");
        let (action, payload) = execute_payload(&again[0]);
        plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(fs::read(&archive).unwrap(), b"original");
        assert!(root_path.join("report (2).zip").is_file());

        let project = root_path.join("project");
        let nested = project.join("子目录");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("说明.txt"), "你好，压缩").unwrap();
        fs::write(nested.join(".DS_Store"), b"junk").unwrap();
        fs::write(project.join("note.txt"), b"hi").unwrap();
        plugin.set_active_context(Some(root_path.clone()), vec![project.clone()]);
        let folder_items = plugin
            .run_query(&ctx(Some("zip"), ""), &CancellationToken::new())
            .await;
        assert_eq!(folder_items[0].title, "Compress project to project.zip");
        let (action, payload) = execute_payload(&folder_items[0]);
        plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap();
        let project_zip = root_path.join("project.zip");
        let project_out = root_path.join("project-out");
        fs::create_dir(&project_out).unwrap();
        assert!(
            Command::new(&unzip)
                .args([
                    "-q",
                    project_zip.to_str().unwrap(),
                    "-d",
                    project_out.to_str().unwrap()
                ])
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(
            fs::read(project_out.join("project/子目录/说明.txt")).unwrap(),
            "你好，压缩".as_bytes()
        );
        assert_eq!(
            fs::read(project_out.join("project/note.txt")).unwrap(),
            b"hi"
        );
        assert!(!project_out.join("project/子目录/.DS_Store").exists());

        let mut many = Vec::new();
        for name in ["one.txt", "two.txt", "three.txt"] {
            let path = root_path.join(name);
            fs::write(&path, name.as_bytes()).unwrap();
            many.push(path);
        }
        plugin.set_active_context(Some(root_path.clone()), many.clone());
        let multi = plugin
            .run_query(&ctx(None, "打包"), &CancellationToken::new())
            .await;
        assert_eq!(multi[0].title, "Compress 3 items to Archive.zip");
        let (action, payload) = execute_payload(&multi[0]);
        plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap();
        let multi_out = root_path.join("multi-out");
        fs::create_dir(&multi_out).unwrap();
        assert!(
            Command::new(&unzip)
                .args([
                    "-q",
                    root_path.join("Archive.zip").to_str().unwrap(),
                    "-d",
                    multi_out.to_str().unwrap()
                ])
                .status()
                .unwrap()
                .success()
        );
        for name in ["one.txt", "two.txt", "three.txt"] {
            assert_eq!(fs::read(multi_out.join(name)).unwrap(), name.as_bytes());
        }

        let secret = sample_password();
        let named = plugin
            .run_query(
                &ctx(Some("zip"), &format!("release -p {secret}")),
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(
            named[0].title,
            "Compress 3 items to release.zip (Encrypted)"
        );
        assert!(named[0].subtitle.contains(PASSWORD_MASK));
        assert_secret_hidden(&named[0].title, secret);
        assert_secret_hidden(&named[0].subtitle, secret);
        let (action, payload) = execute_payload(&named[0]);
        assert_secret_hidden(payload, secret);
        let outcome = plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap();
        let toast = outcome.toast.unwrap();
        let release = root_path.join("release.zip");
        assert_eq!(
            toast,
            format!(
                "Created encrypted release.zip ({})",
                format_byte_size(fs::metadata(&release).unwrap().len())
            )
        );
        assert_secret_hidden(&toast, secret);
        assert!(!toast.contains(PASSWORD_MASK));
        let bad = root_path.join("bad-pass");
        fs::create_dir(&bad).unwrap();
        let wrong = Command::new(&unzip)
            .args([
                "-q",
                "-P",
                "wrongpass",
                release.to_str().unwrap(),
                "-d",
                bad.to_str().unwrap(),
            ])
            .status()
            .unwrap();
        assert!(!wrong.success());
        assert!(fs::read_dir(&bad).unwrap().next().is_none());
        let good = root_path.join("good-pass");
        fs::create_dir(&good).unwrap();
        assert!(
            Command::new(&unzip)
                .args([
                    "-q",
                    "-P",
                    secret,
                    release.to_str().unwrap(),
                    "-d",
                    good.to_str().unwrap()
                ])
                .status()
                .unwrap()
                .success()
        );
        for name in ["one.txt", "two.txt", "three.txt"] {
            assert_eq!(fs::read(good.join(name)).unwrap(), name.as_bytes());
        }

        plugin.set_active_context(None, vec![release.clone()]);
        let extract_items = plugin
            .run_query(
                &ctx(Some("zip"), &format!("-p {secret}")),
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(extract_items[0].title, "Extract release.zip (Password)");
        assert!(extract_items[0].subtitle.contains(PASSWORD_MASK));
        assert_secret_hidden(&extract_items[0].title, secret);
        assert_secret_hidden(&extract_items[0].subtitle, secret);
        let (action, payload) = execute_payload(&extract_items[0]);
        assert_eq!(action, "extract");
        assert_secret_hidden(payload, secret);
        let extracted = plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap();
        let toast = extracted.toast.unwrap();
        assert!(toast.starts_with("Created release ("));
        assert_secret_hidden(&toast, secret);
        let extracted_dir = root_path.join("release");
        assert_eq!(tree(&extracted_dir.join("one.txt")).len(), 1);
        assert_eq!(fs::read(extracted_dir.join("one.txt")).unwrap(), b"one.txt");

        let metachar = "a;touch-pwned";
        plugin.set_active_context(Some(root_path.clone()), vec![single.clone()]);
        let tricky = plugin
            .run_query(
                &ctx(Some("zip"), &format!("-p {metachar}")),
                &CancellationToken::new(),
            )
            .await;
        assert!(tricky[0].title.contains("(Encrypted)"));
        assert_secret_hidden(&tricky[0].title, metachar);
        assert_secret_hidden(&tricky[0].subtitle, metachar);
        let (action, payload) = execute_payload(&tricky[0]);
        assert_secret_hidden(payload, metachar);
        let tricky_outcome = plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap();
        assert!(!root_path.join("pwned").exists());
        assert_secret_hidden(&tricky_outcome.toast.unwrap(), metachar);
        let tricky_zip = root_path.join("report (3).zip");
        assert!(tricky_zip.is_file(), "expected {}", tricky_zip.display());
        let tricky_out = root_path.join("tricky-out");
        fs::create_dir(&tricky_out).unwrap();
        assert!(
            Command::new(&unzip)
                .args([
                    "-q",
                    "-P",
                    metachar,
                    tricky_zip.to_str().unwrap(),
                    "-d",
                    tricky_out.to_str().unwrap()
                ])
                .status()
                .unwrap()
                .success()
        );
        assert_eq!(
            fs::read(tricky_out.join("report.pdf")).unwrap(),
            b"pdf-bytes"
        );

        plugin.set_active_context(None, Vec::new());
        let explicit = plugin
            .run_query(
                &ctx(Some("zip"), single.to_str().unwrap()),
                &CancellationToken::new(),
            )
            .await;
        assert!(
            explicit[0]
                .title
                .starts_with("Compress report.pdf to report"),
            "{}",
            explicit[0].title
        );

        let slip = root_path.join("slip.zip");
        fs::write(
            &slip,
            stored_zip(&[zip_entry_named(b"../escape.txt", 5)], b""),
        )
        .unwrap();
        plugin.set_active_context(None, vec![slip.clone()]);
        let slip_items = plugin
            .run_query(&ctx(Some("zip"), ""), &CancellationToken::new())
            .await;
        let extract = slip_items
            .iter()
            .find(|item| item.title.starts_with("Extract "))
            .unwrap();
        let (action, payload) = execute_payload(extract);
        let error = plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(error.to_string().contains("unsafe"));
        assert!(!root_path.join("evil.txt").exists());
        assert!(!root_path.join("slip").exists());
        let _ = zip;
    }

    #[test]
    fn windows_archive_commands_are_explicit_and_password_needs_7z() {
        let directory = Path::new(r"C:\work");
        let destination = Path::new(r"C:\work\report.zip");
        let relative = PathBuf::from("notes.txt");
        let compress =
            windows_tar_compress_args(destination, directory, std::slice::from_ref(&relative));
        let rendered = compress
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            rendered,
            vec![
                "--force-local".to_owned(),
                "-a".to_owned(),
                "-c".to_owned(),
                "-f".to_owned(),
                r"C:\work\report.zip".to_owned(),
                "-C".to_owned(),
                r"C:\work".to_owned(),
                "--".to_owned(),
                "./notes.txt".to_owned(),
            ]
        );
        let extract = windows_tar_extract_args(destination, directory);
        assert!(extract.iter().any(|arg| arg == "--force-local"));
        assert!(extract.iter().any(|arg| arg == "-x"));
        let seven = seven_zip_compress_args(destination, &[relative], Some("secret"));
        let seven_rendered = seven
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(seven_rendered[0], "a");
        assert!(seven_rendered.iter().any(|arg| arg == "-psecret"));
        assert!(seven_rendered.iter().any(|arg| arg == "-mem=AES256"));
        let listed = seven_zip_list_args(destination, Some("secret"));
        assert!(listed.iter().any(|arg| arg == "-slt"));
        let script =
            powershell_compress_script(destination, &[PathBuf::from(r"C:\work\notes.txt")]);
        assert!(script.contains("Compress-Archive"));
        assert!(script.contains("notes.txt"));
        let expand = powershell_extract_script(destination, directory);
        assert!(expand.starts_with("Expand-Archive"));
        assert!(WINDOWS_ZIP_PASSWORD_MESSAGE.contains("7-Zip"));
        assert!(WINDOWS_ZIP_PASSWORD_MESSAGE.contains("password"));
        let paths = parse_7z_slt_paths("Path = report.zip\nPath = notes.txt\nPath = ../evil.txt\n");
        assert_eq!(
            paths,
            vec!["notes.txt".to_owned(), "../evil.txt".to_owned()]
        );
        assert!(entry_is_safe("notes.txt"));
        assert!(!entry_is_safe("../evil.txt"));
        let args = powershell_command_args("Expand-Archive");
        assert_eq!(args[0], "-NoProfile");
        assert_eq!(args[3], "Expand-Archive");
    }

    #[test]
    fn zip_safety_accepts_normal_encrypted_and_zip64_archives() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ok.zip");
        fs::write(
            &path,
            stored_zip(
                &[
                    zip_entry(b"notes/readme.txt", b"hello".len()),
                    zip_entry(b"notes/nested.txt", b"yo".len()),
                    zip_entry(b"dir/", 0),
                    zip_entry(b"weird..name.txt", b"ok".len()),
                    zip_entry_with_extra(b"extra.txt", b"abc".len(), b"\x55\x54\x05\x00abcde"),
                ],
                b"archive-comment",
            ),
        )
        .unwrap();
        let report = inspect_zip_safety(&path).unwrap();
        assert_eq!(report.entry_count, 5);
        assert_eq!(report.total_uncompressed, 12);
        assert_eq!(report.total_compressed, report.total_uncompressed);

        let encrypted = dir.path().join("enc.zip");
        let mut secret = zip_entry(b"secret.txt", b"payload".len());
        secret.flags = 1;
        fs::write(&encrypted, stored_zip(&[secret], b"")).unwrap();
        let encrypted_report = inspect_zip_safety(&encrypted).unwrap();
        assert_eq!(encrypted_report.entry_count, 1);
        assert_eq!(encrypted_report.total_uncompressed, 7);
        assert_eq!(encrypted_report.total_compressed, 7);

        let zip64 = dir.path().join("zip64.zip");
        fs::write(&zip64, zip64_single_entry()).unwrap();
        let zip64_report = inspect_zip_safety(&zip64).unwrap();
        assert_eq!(zip64_report.entry_count, 1);
        assert_eq!(zip64_report.total_uncompressed, 2);
        assert_eq!(zip64_report.total_compressed, 2);

        let real = dir.path().join("real.zip");
        fs::write(dir.path().join("a.txt"), b"hello").unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub").join("b.txt"), b"world!").unwrap();
        if let Ok(zip_bin) = tool("zip") {
            let status = Command::new(zip_bin)
                .args(["-q", "-r", "-y", "real.zip", "a.txt", "sub"])
                .current_dir(dir.path())
                .status()
                .unwrap();
            assert!(status.success());
            let real_report = inspect_zip_safety(&real).unwrap();
            assert!(real_report.entry_count >= 2, "{}", real_report.entry_count);
            assert!(real_report.total_uncompressed >= 11);
        }
    }

    #[test]
    fn zip_safety_rejects_unix_symlink_before_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("link.zip");
        let mut entry = zip_entry(b"link.txt", 4);
        entry.version_made_by = (3 << 8) | 30;
        entry.external_attrs = 0o120000 << 16;
        fs::write(&path, stored_zip(&[entry], b"")).unwrap();
        let message = inspect_zip_safety(&path).unwrap_err().to_string();
        assert!(message.contains("symlink or special file"), "{message}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

        let special = dir.path().join("fifo.zip");
        let mut fifo = zip_entry(b"fifo.txt", 1);
        fifo.version_made_by = 3 << 8;
        fifo.external_attrs = 0o010000 << 16;
        fs::write(&special, stored_zip(&[fifo], b"")).unwrap();
        let special_message = inspect_zip_safety(&special).unwrap_err().to_string();
        assert!(
            special_message.contains("symlink or special file"),
            "{special_message}"
        );

        let regular = dir.path().join("file.zip");
        let mut file = zip_entry(b"notes.txt", 3);
        file.version_made_by = (3 << 8) | 30;
        file.external_attrs = 0o100644 << 16;
        fs::write(&regular, stored_zip(&[file], b"")).unwrap();
        assert!(inspect_zip_safety(&regular).is_ok());
    }

    #[test]
    fn zip_safety_rejects_zip_slip_paths() {
        for name in [
            b"../escape.txt".as_slice(),
            b"sub/../../escape.txt".as_slice(),
            b"/etc/passwd".as_slice(),
            br"C:\evil.txt".as_slice(),
            b"safe/\0hidden".as_slice(),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("slip.zip");
            fs::write(&path, stored_zip(&[zip_entry_named(name, 1)], b"")).unwrap();
            let message = inspect_zip_safety(&path).unwrap_err().to_string();
            assert_eq!(
                message, "Refused to extract archive: unsafe path entry (Zip-Slip)",
                "{name:?}"
            );
        }
    }

    #[test]
    fn zip_safety_rejects_bombs_size_limits_and_corrupt_directories() {
        let dir = tempfile::tempdir().unwrap();
        let bomb = dir.path().join("bomb.zip");
        let mut bomb_entry = zip_entry(b"payload.bin", 10 * 1024);
        bomb_entry.uncompressed = 200 * 1024 * 1024;
        fs::write(&bomb, stored_zip(&[bomb_entry], b"")).unwrap();
        let bomb_message = inspect_zip_safety(&bomb).unwrap_err().to_string();
        assert!(
            bomb_message.contains("suspected ZIP bomb (compression ratio 20480:1)"),
            "{bomb_message}"
        );

        let huge = dir.path().join("huge.zip");
        let mut huge_entry = zip_entry(b"huge.bin", 32);
        huge_entry.uncompressed = u32::try_from((2u64 * 1024 * 1024 * 1024) + 1).unwrap();
        fs::write(&huge, stored_zip(&[huge_entry], b"")).unwrap();
        let huge_message = inspect_zip_safety(&huge).unwrap_err().to_string();
        assert_eq!(
            huge_message,
            "Refused to extract archive: uncompressed size exceeds 2 GiB safety limit"
        );

        let crowded = dir.path().join("crowded.zip");
        let mut crowded_bytes = stored_zip(&[zip_entry(b"one.txt", 1)], b"");
        let count = 50_001u16;
        let eocd = crowded_bytes.len() - 22;
        crowded_bytes[eocd + 8..eocd + 10].copy_from_slice(&count.to_le_bytes());
        crowded_bytes[eocd + 10..eocd + 12].copy_from_slice(&count.to_le_bytes());
        fs::write(&crowded, crowded_bytes).unwrap();
        let crowded_message = inspect_zip_safety(&crowded).unwrap_err().to_string();
        assert!(
            crowded_message.contains("entry count exceeds 50000"),
            "{crowded_message}"
        );

        let truncated = dir.path().join("truncated.zip");
        let mut truncated_bytes = stored_zip(&[zip_entry(b"one.txt", 4)], b"");
        let eocd = truncated_bytes.len() - 22;
        truncated_bytes[eocd + 12..eocd + 16].copy_from_slice(&10u32.to_le_bytes());
        fs::write(&truncated, truncated_bytes).unwrap();
        let truncated_message = inspect_zip_safety(&truncated).unwrap_err().to_string();
        assert!(
            truncated_message.contains("malformed ZIP header"),
            "{truncated_message}"
        );

        let overlap = dir.path().join("overlap.zip");
        let mut second = zip_entry(b"b.txt", 2);
        second.local_offset = Some(0);
        fs::write(&overlap, stored_zip(&[zip_entry(b"a.txt", 2), second], b"")).unwrap();
        let overlap_message = inspect_zip_safety(&overlap).unwrap_err().to_string();
        assert!(
            overlap_message.contains("overlapping or corrupt local header offsets"),
            "{overlap_message}"
        );

        let corrupt = dir.path().join("corrupt.zip");
        let mut escaped = zip_entry(b"a.txt", 1);
        escaped.local_offset = Some(100_000);
        fs::write(&corrupt, stored_zip(&[escaped], b"")).unwrap();
        let corrupt_message = inspect_zip_safety(&corrupt).unwrap_err().to_string();
        assert!(
            corrupt_message.contains("overlapping or corrupt local header offsets"),
            "{corrupt_message}"
        );

        let garbage = dir.path().join("garbage.zip");
        fs::write(&garbage, b"PK").unwrap();
        assert!(
            inspect_zip_safety(&garbage)
                .unwrap_err()
                .to_string()
                .contains("malformed")
        );
    }

    #[tokio::test]
    async fn extract_rejects_malicious_zip_without_creating_files() {
        let root = tempfile::tempdir().unwrap();
        let root_path = root.path().to_path_buf();
        let archive = root_path.join("bomb.zip");
        let mut bomb_entry = zip_entry(b"payload.bin", 10 * 1024);
        bomb_entry.uncompressed = 200 * 1024 * 1024;
        fs::write(&archive, stored_zip(&[bomb_entry], b"")).unwrap();
        let plugin = ArchiveCompressPlugin::new();
        plugin.set_active_context(None, vec![archive.clone()]);
        let items = plugin
            .run_query(&ctx(Some("zip"), ""), &CancellationToken::new())
            .await;
        let extract = items
            .iter()
            .find(|item| item.title.starts_with("Extract "))
            .unwrap();
        let (action, payload) = execute_payload(extract);
        let error = plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("suspected ZIP bomb"), "{message}");
        assert!(!root_path.join("bomb").exists());
        assert!(!root_path.join("payload.bin").exists());
        assert_eq!(fs::read_dir(&root_path).unwrap().count(), 1);

        let slip = root_path.join("slip.zip");
        fs::write(
            &slip,
            stored_zip(&[zip_entry_named(b"../escape.txt", 5)], b""),
        )
        .unwrap();
        plugin.set_active_context(None, vec![slip.clone()]);
        let slip_items = plugin
            .run_query(&ctx(Some("zip"), ""), &CancellationToken::new())
            .await;
        let slip_extract = slip_items
            .iter()
            .find(|item| item.title.starts_with("Extract "))
            .unwrap();
        let (action, payload) = execute_payload(slip_extract);
        let slip_error = plugin
            .run_execute(action, payload, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(slip_error.to_string().contains("Zip-Slip"), "{slip_error}");
        assert!(!root_path.join("slip").exists());
        assert!(!root_path.join("escape.txt").exists());
        assert!(archive.is_file());
        assert!(slip.is_file());
    }

    struct ZipFixture {
        name: &'static [u8],
        flags: u16,
        compressed: u32,
        uncompressed: u32,
        payload_len: usize,
        extra: &'static [u8],
        local_offset: Option<u32>,
        version_made_by: u16,
        external_attrs: u32,
    }

    fn zip_entry(name: &'static [u8], payload_len: usize) -> ZipFixture {
        zip_entry_named(name, payload_len)
    }

    fn zip_entry_named(name: &'static [u8], payload_len: usize) -> ZipFixture {
        ZipFixture {
            name,
            flags: 0,
            compressed: u32::try_from(payload_len).unwrap(),
            uncompressed: u32::try_from(payload_len).unwrap(),
            payload_len,
            extra: b"",
            local_offset: None,
            version_made_by: 20,
            external_attrs: 0,
        }
    }

    fn zip_entry_with_extra(
        name: &'static [u8],
        payload_len: usize,
        extra: &'static [u8],
    ) -> ZipFixture {
        let mut entry = zip_entry(name, payload_len);
        entry.extra = extra;
        entry
    }

    fn stored_zip(entries: &[ZipFixture], comment: &[u8]) -> Vec<u8> {
        let mut locals = Vec::new();
        let mut offsets = Vec::with_capacity(entries.len());
        for entry in entries {
            if let Some(offset) = entry.local_offset {
                offsets.push(offset);
                continue;
            }
            offsets.push(u32::try_from(locals.len()).unwrap());
            locals.extend_from_slice(b"PK\x03\x04");
            push_u16(&mut locals, 20);
            push_u16(&mut locals, entry.flags);
            push_u16(&mut locals, 0);
            push_u16(&mut locals, 0);
            push_u16(&mut locals, 0);
            push_u32(&mut locals, 0);
            push_u32(&mut locals, u32::try_from(entry.payload_len).unwrap());
            push_u32(&mut locals, entry.uncompressed);
            push_u16(&mut locals, u16::try_from(entry.name.len()).unwrap());
            push_u16(&mut locals, 0);
            locals.extend_from_slice(entry.name);
            locals.resize(locals.len() + entry.payload_len, 0);
        }
        let mut directory = Vec::new();
        for (entry, offset) in entries.iter().zip(offsets) {
            directory.extend_from_slice(b"PK\x01\x02");
            push_u16(&mut directory, entry.version_made_by);
            push_u16(&mut directory, 20);
            push_u16(&mut directory, entry.flags);
            push_u16(&mut directory, 0);
            push_u16(&mut directory, 0);
            push_u16(&mut directory, 0);
            push_u32(&mut directory, 0);
            push_u32(&mut directory, entry.compressed);
            push_u32(&mut directory, entry.uncompressed);
            push_u16(&mut directory, u16::try_from(entry.name.len()).unwrap());
            push_u16(&mut directory, u16::try_from(entry.extra.len()).unwrap());
            push_u16(&mut directory, 0);
            push_u16(&mut directory, 0);
            push_u16(&mut directory, 0);
            push_u32(&mut directory, entry.external_attrs);
            push_u32(&mut directory, offset);
            directory.extend_from_slice(entry.name);
            directory.extend_from_slice(entry.extra);
        }
        let mut archive = locals;
        let cd_offset = u32::try_from(archive.len()).unwrap();
        let cd_size = u32::try_from(directory.len()).unwrap();
        archive.extend_from_slice(&directory);
        archive.extend_from_slice(b"PK\x05\x06");
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        let count = u16::try_from(entries.len()).unwrap();
        push_u16(&mut archive, count);
        push_u16(&mut archive, count);
        push_u32(&mut archive, cd_size);
        push_u32(&mut archive, cd_offset);
        push_u16(&mut archive, u16::try_from(comment.len()).unwrap());
        archive.extend_from_slice(comment);
        archive
    }

    fn zip64_single_entry() -> Vec<u8> {
        let mut archive = Vec::new();
        archive.extend_from_slice(b"PK\x03\x04");
        push_u16(&mut archive, 45);
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        push_u32(&mut archive, 0);
        push_u32(&mut archive, 2);
        push_u32(&mut archive, 2);
        push_u16(&mut archive, 5);
        push_u16(&mut archive, 0);
        archive.extend_from_slice(b"a.txt");
        archive.extend_from_slice(b"hi");
        let cd_offset = u64::try_from(archive.len()).unwrap();
        archive.extend_from_slice(b"PK\x01\x02");
        push_u16(&mut archive, 45);
        push_u16(&mut archive, 45);
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        push_u32(&mut archive, 0);
        push_u32(&mut archive, u32::MAX);
        push_u32(&mut archive, u32::MAX);
        push_u16(&mut archive, 5);
        push_u16(&mut archive, 28);
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        push_u16(&mut archive, 0);
        push_u32(&mut archive, 0);
        push_u32(&mut archive, u32::MAX);
        archive.extend_from_slice(b"a.txt");
        push_u16(&mut archive, 0x0001);
        push_u16(&mut archive, 24);
        push_u64(&mut archive, 2);
        push_u64(&mut archive, 2);
        push_u64(&mut archive, 0);
        let cd_size = u64::try_from(archive.len()).unwrap() - cd_offset;
        let zip64_offset = u64::try_from(archive.len()).unwrap();
        archive.extend_from_slice(b"PK\x06\x06");
        push_u64(&mut archive, 44);
        push_u16(&mut archive, 45);
        push_u16(&mut archive, 45);
        push_u32(&mut archive, 0);
        push_u32(&mut archive, 0);
        push_u64(&mut archive, 1);
        push_u64(&mut archive, 1);
        push_u64(&mut archive, cd_size);
        push_u64(&mut archive, cd_offset);
        archive.extend_from_slice(b"PK\x06\x07");
        push_u32(&mut archive, 0);
        push_u64(&mut archive, zip64_offset);
        push_u32(&mut archive, 1);
        archive.extend_from_slice(b"PK\x05\x06");
        push_u16(&mut archive, u16::MAX);
        push_u16(&mut archive, u16::MAX);
        push_u16(&mut archive, u16::MAX);
        push_u16(&mut archive, u16::MAX);
        push_u32(&mut archive, u32::MAX);
        push_u32(&mut archive, u32::MAX);
        push_u16(&mut archive, 0);
        archive
    }

    fn push_u16(buffer: &mut Vec<u8>, value: u16) {
        buffer.extend_from_slice(&value.to_le_bytes());
    }

    fn push_u32(buffer: &mut Vec<u8>, value: u32) {
        buffer.extend_from_slice(&value.to_le_bytes());
    }

    fn push_u64(buffer: &mut Vec<u8>, value: u64) {
        buffer.extend_from_slice(&value.to_le_bytes());
    }
}
