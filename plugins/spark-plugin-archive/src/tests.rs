use std::collections::HashMap;
use std::path::PathBuf;

use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, FsStat, HostApi, QueryInput};

use super::exec::run_job;
use super::plan::{PASSWORD_MASK, items_for, parse_archive_args, redact};
use super::zip_safety::{inspect_zip, unsafe_zip_path};

struct MemHost {
    files: HashMap<String, Vec<u8>>,
    os: String,
    execs: std::sync::Mutex<Vec<String>>,
}

impl HostApi for MemHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: Some("/work".into()),
            selected_files: vec!["/work/notes.txt".into()],
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: Some("/home".into()),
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

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| "missing".into())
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
    let slip = zip_with(b"../escape", 4, 4, 20, 0);
    assert!(inspect_zip(&slip).unwrap_err().contains("Zip-Slip"));
    let link = zip_with(b"link", 4, 4, (3 << 8) | 20, 0o120000 << 16);
    assert!(inspect_zip(&link).unwrap_err().contains("symlink"));
    let bomb = zip_with(b"bomb", 1, (64 * 1024 * 1024) + 2, 20, 0);
    let err = inspect_zip(&bomb).unwrap_err();
    assert!(err.contains("ZIP bomb"), "{err}");
}

#[test]
fn extract_does_not_call_unzip_after_a_bomb() {
    let bomb = zip_with(b"bomb", 1, (64 * 1024 * 1024) + 2, 20, 0);
    let host = MemHost {
        files: HashMap::from([("/work/bomb.zip".into(), bomb)]),
        os: "macos".into(),
        execs: std::sync::Mutex::new(Vec::new()),
    };
    let job = super::plan::JobPayload {
        op: "extract".into(),
        sources: vec!["/work/bomb.zip".into()],
        directory: "/work".into(),
        stem: "bomb".into(),
        secret_id: None,
        encrypted: false,
    };
    let err = run_job(&host, &job, None).unwrap_err();
    assert!(err.contains("ZIP bomb"), "{err}");
    assert!(host.execs.lock().unwrap().is_empty());
}

#[test]
fn password_is_masked_in_rows_and_redacted_text() {
    let parsed = parse_archive_args("zip -p hunter2 notes /work/notes.txt");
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
fn query_uses_the_selected_file() {
    let host = MemHost {
        files: HashMap::new(),
        os: "macos".into(),
        execs: std::sync::Mutex::new(Vec::new()),
    };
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
