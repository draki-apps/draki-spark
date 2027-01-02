use std::collections::HashMap;
use std::path::{Path, PathBuf};

use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, FsStat, HostApi, QueryInput};

use super::argv::{safe_path_arg, seven_zip_compress, tar_extract, tar_list, unzip_argv, zip_argv};
use super::exec::run_job;
use super::names::sanitize_stem;
use super::plan::{PASSWORD_MASK, entry_is_safe, items_for, parse_archive_args, redact};
use super::zip_safety::{inspect_zip, unsafe_zip_path};

struct MemHost {
    files: HashMap<String, Vec<u8>>,
    os: String,
    home: String,
    selected: Vec<String>,
    execs: std::sync::Mutex<Vec<String>>,
}

impl MemHost {
    fn new(os: &str) -> Self {
        Self {
            files: HashMap::new(),
            os: os.into(),
            home: "/var/spark".into(),
            selected: vec!["/work/notes.txt".into()],
            execs: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl HostApi for MemHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: Some("/work".into()),
            selected_files: self.selected.clone(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: Some(self.home.clone()),
            desktop_dir: None,
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        Ok(match self.files.get(path) {
            Some(bytes) => FsStat {
                exists: true,
                is_dir: false,
                is_file: true,
                size: bytes.len() as u64,
                modified_ms: 0,
            },
            None => FsStat {
                exists: false,
                is_dir: false,
                is_file: false,
                size: 0,
                modified_ms: 0,
            },
        })
    }

    fn fs_read_bytes(&self, _path: &str) -> Result<Vec<u8>, String> {
        Err("full-RAM fs_read_bytes must not be used for zip inspection".into())
    }

    fn fs_read_chunk(&self, path: &str, offset: u64, len: u32) -> Result<Vec<u8>, String> {
        let bytes = self.files.get(path).ok_or_else(|| "missing".to_owned())?;
        let start = usize::try_from(offset).unwrap_or(bytes.len());
        if start >= bytes.len() {
            return Ok(Vec::new());
        }
        let end = start.saturating_add(len as usize).min(bytes.len());
        Ok(bytes[start..end].to_vec())
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.execs
            .lock()
            .unwrap()
            .push(format!("{} {}", req.program, req.args.join(" ")));
        Ok(ExecResponse {
            exit_code: 0,
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

fn local_file(name: &[u8], compressed: u32, uncompressed: u32) -> Vec<u8> {
    let mut local = Vec::new();
    local.extend_from_slice(&0x04034b50u32.to_le_bytes());
    local.extend_from_slice(&20u16.to_le_bytes());
    local.extend_from_slice(&0u16.to_le_bytes());
    local.extend_from_slice(&0u16.to_le_bytes());
    local.extend_from_slice(&0u16.to_le_bytes());
    local.extend_from_slice(&0u16.to_le_bytes());
    local.extend_from_slice(&0u32.to_le_bytes());
    local.extend_from_slice(&compressed.to_le_bytes());
    local.extend_from_slice(&uncompressed.to_le_bytes());
    local.extend_from_slice(&(name.len() as u16).to_le_bytes());
    local.extend_from_slice(&0u16.to_le_bytes());
    local.extend_from_slice(name);
    local.extend(std::iter::repeat_n(b'A', compressed as usize));
    local
}

fn zip_with(name: &[u8], compressed: u32, uncompressed: u32, made_by: u16, attrs: u32) -> Vec<u8> {
    let local = local_file(name, compressed, uncompressed);
    let local_off = 0u32;
    let mut central = Vec::new();
    central.extend_from_slice(&0x02014b50u32.to_le_bytes());
    central.extend_from_slice(&made_by.to_le_bytes());
    central.extend_from_slice(&20u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u32.to_le_bytes());
    central.extend_from_slice(&compressed.to_le_bytes());
    central.extend_from_slice(&uncompressed.to_le_bytes());
    central.extend_from_slice(&(name.len() as u16).to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&attrs.to_le_bytes());
    central.extend_from_slice(&local_off.to_le_bytes());
    central.extend_from_slice(name);
    let mut zip = local;
    let cd_off = zip.len() as u32;
    zip.extend_from_slice(&central);
    let cd_size = central.len() as u32;
    zip.extend_from_slice(&0x06054b50u32.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&1u16.to_le_bytes());
    zip.extend_from_slice(&1u16.to_le_bytes());
    zip.extend_from_slice(&cd_size.to_le_bytes());
    zip.extend_from_slice(&cd_off.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip
}

#[test]
fn rejects_zip_slip_symlink_and_declared_bomb() {
    assert!(unsafe_zip_path(b"../etc/passwd"));
    assert!(unsafe_zip_path(b"/etc/passwd"));
    assert!(unsafe_zip_path(b"\\windows\\system"));
    assert!(unsafe_zip_path(b"C:evil"));
    assert!(unsafe_zip_path(b"ok\0name"));
    assert!(!unsafe_zip_path(b"docs/notes.txt"));
    assert!(!entry_is_safe("foo\\..\\evil"));
    assert!(!entry_is_safe("C:\\Windows\\win.ini"));
    assert!(entry_is_safe("docs/notes.txt"));
    let slip = zip_with(b"../escape", 4, 4, 20, 0);
    assert!(inspect_zip(&slip).unwrap_err().contains("Zip-Slip"));
    let link = zip_with(b"link", 4, 4, (3 << 8) | 20, 0o120000 << 16);
    assert!(inspect_zip(&link).unwrap_err().contains("symlink"));
    let bomb = zip_with(b"bomb", 1, (64 * 1024 * 1024) + 2, 20, 0);
    let err = inspect_zip(&bomb).unwrap_err();
    assert!(err.contains("ZIP bomb"), "{err}");
}

#[test]
fn extract_uses_chunked_inspection_and_blocks_bombs_without_full_ram_read() {
    let bomb = zip_with(b"bomb", 1, (64 * 1024 * 1024) + 2, 20, 0);
    let safe = zip_with(b"notes.txt", 4, 4, 20, 0);
    let mut host = MemHost::new("macos");
    host.files = HashMap::from([
        ("/work/bomb.zip".into(), bomb),
        ("/work/safe.zip".into(), safe),
    ]);
    let bomb_job = super::plan::JobPayload {
        op: "extract".into(),
        sources: vec!["/work/bomb.zip".into()],
        directory: "/work".into(),
        stem: "bomb".into(),
        secret_id: None,
        encrypted: false,
    };
    let err = run_job(&host, &bomb_job, None).unwrap_err();
    assert!(err.contains("ZIP bomb"), "{err}");
    assert!(host.execs.lock().unwrap().is_empty());

    let safe_job = super::plan::JobPayload {
        op: "extract".into(),
        sources: vec!["/work/safe.zip".into()],
        directory: "/work".into(),
        stem: "safe".into(),
        secret_id: None,
        encrypted: false,
    };
    run_job(&host, &safe_job, None).unwrap();
    assert_eq!(host.execs.lock().unwrap().len(), 1);
}

#[test]
fn argv_and_stems_prevent_flag_injection() {
    assert!(sanitize_stem("-TT").is_none());
    assert!(sanitize_stem(".-evil").is_none());
    assert!(sanitize_stem("C:evil").is_none());
    assert_eq!(sanitize_stem("release-1").as_deref(), Some("release-1"));

    let zip_args = zip_argv(
        Path::new("-out.zip"),
        &[PathBuf::from("-TT"), PathBuf::from("notes.txt")],
        None,
    );
    assert!(zip_args.contains(&"./-out.zip".to_owned()));
    assert!(zip_args.contains(&"./-TT".to_owned()));
    assert!(zip_args.contains(&"./notes.txt".to_owned()));
    assert!(!zip_args.contains(&"-TT".to_owned()));

    // Windows drive paths stay absolute without a bogus `./` prefix on WASI targets.
    assert_eq!(
        safe_path_arg(Path::new("C:\\Work\\out.zip")),
        "C:\\Work\\out.zip"
    );
    let win_7z = seven_zip_compress(
        Path::new("C:\\Work\\out.zip"),
        &[PathBuf::from("notes.txt")],
        Some("pw"),
    );
    assert!(win_7z.contains(&"C:\\Work\\out.zip".to_owned()));

    let unzip_args = unzip_argv(Path::new("-evil.zip"), Path::new("-dest"), None);
    let sep = unzip_args.iter().position(|arg| arg == "--").unwrap();
    assert_eq!(unzip_args[sep + 1], "./-evil.zip");
    assert!(unzip_args.contains(&"./-dest".to_owned()));

    let list_args = tar_list(Path::new("-archive.tar"));
    assert_eq!(list_args, vec!["-tf", "./-archive.tar", "--"]);
    let extract_args = tar_extract(Path::new("-archive.tar"), Path::new("-dest"));
    assert_eq!(
        extract_args,
        vec!["-xf", "./-archive.tar", "-C", "./-dest", "--"]
    );

    let host = MemHost::new("macos");
    let bad_stem_job = super::plan::JobPayload {
        op: "compress".into(),
        sources: vec!["/work/notes.txt".into()],
        directory: "/work".into(),
        stem: "-TT".into(),
        secret_id: None,
        encrypted: false,
    };
    let err = run_job(&host, &bad_stem_job, None).unwrap_err();
    assert!(err.contains("unsafe archive stem"), "{err}");
}

#[test]
fn password_is_masked_in_rows_and_redacted_text() {
    let parsed = parse_archive_args("zip --pass=hunter2 notes /work/notes.txt");
    assert_eq!(parsed.password.as_deref(), Some("hunter2"));
    let items = items_for(
        &parsed,
        &[PathBuf::from("/work/notes.txt")],
        Some("pw-1".into()),
        |_| false,
    );
    let blob = items
        .iter()
        .map(|item| format!("{} {}", item.title, item.subtitle))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(blob.contains(PASSWORD_MASK));
    assert!(!blob.contains("hunter2"));
    assert_eq!(
        redact("bad hunter2", Some("hunter2")),
        format!("bad {PASSWORD_MASK}")
    );
}

#[test]
fn windows_paths_tilde_expansion_tar_extract_and_safe_errors() {
    // Windows backslash paths compress into sibling `.zip` using native `\` separator.
    let mut win_host = MemHost::new("windows");
    win_host.home = "C:\\Work\\spark".into();
    win_host.selected = vec!["C:\\Work\\spark\\Docs\\report.docx".into()];

    let win_items = super::guest::query_with(
        &win_host,
        &QueryInput {
            raw_query: "zip".into(),
            trigger: Some("zip".into()),
            terms: "".into(),
            limit: 8,
        },
    )
    .unwrap();
    assert_eq!(
        win_items[0].path.as_deref(),
        Some("C:\\Work\\spark\\Docs\\report.zip")
    );
    let outcome =
        super::guest::execute_with(&win_host, "compress", &win_items[0].primary_action.target)
            .unwrap();
    assert_eq!(outcome.toast.as_deref(), Some("Created report.zip"));

    // Tilde path expansion (`zip backup ~/Documents/notes.txt`) and 12+ password typing strokes
    // without premature secret eviction!
    let mut mac_host = MemHost::new("macos");
    let mut first_payload = String::new();
    for step in 1..=12 {
        let items = super::guest::query_with(
            &mac_host,
            &QueryInput {
                raw_query: "zip".into(),
                trigger: Some("zip".into()),
                terms: format!("-p secret{step} backup ~/Documents/notes.txt"),
                limit: 8,
            },
        )
        .unwrap();
        if step == 1 {
            first_payload = items[0].primary_action.target.clone();
            assert_eq!(
                items[0].path.as_deref(),
                Some("/var/spark/Documents/backup.zip")
            );
        }
    }
    let enc_outcome = super::guest::execute_with(&mac_host, "compress", &first_payload).unwrap();
    assert_eq!(
        enc_outcome.toast.as_deref(),
        Some("Created encrypted backup.zip")
    );

    // Selecting a `.tar.gz` offers Extract with clean `release` stem (not `release.tar`).
    mac_host.selected = vec!["/work/release.tar.gz".into()];
    let tar_items = super::guest::query_with(
        &mac_host,
        &QueryInput {
            raw_query: "zip".into(),
            trigger: Some("zip".into()),
            terms: "".into(),
            limit: 8,
        },
    )
    .unwrap();
    assert_eq!(tar_items[0].primary_action.id, "extract");
    assert_eq!(tar_items[0].path.as_deref(), Some("/work/release"));

    // Overwrite refusal error redacts full host directory path.
    mac_host
        .files
        .insert("/private/vault/taken.zip".into(), vec![1]);
    let clobber_job = super::plan::JobPayload {
        op: "compress".into(),
        sources: vec!["/private/vault/a.txt".into()],
        directory: "/private/vault".into(),
        stem: "taken".into(),
        secret_id: None,
        encrypted: false,
    };
    let clobber_err = run_job(&mac_host, &clobber_job, None).unwrap_err();
    assert_eq!(clobber_err, "refusing to overwrite taken.zip");
    assert!(!clobber_err.contains("/private/vault"));
}

#[test]
fn query_uses_the_selected_file() {
    let host = MemHost::new("macos");
    let items = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "zip".into(),
            trigger: Some("zip".into()),
            terms: "".into(),
            limit: 8,
        },
    )
    .unwrap();
    assert!(items.iter().any(|item| item.title.contains("notes.txt")));
}
