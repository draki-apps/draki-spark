use std::collections::HashMap;

use spark_plugin_guest::{ActionKind, ActiveContext, FsStat, HostApi, QueryInput};

use super::digest::{decode_base64, digest_bytes, encode_base64, is_checksum_hex};
use super::items::{execute_with, query_with};

struct MapHost {
    files: HashMap<String, Vec<u8>>,
    canceled_after: u32,
    reads: std::cell::Cell<u32>,
    selected: Vec<String>,
}

impl HostApi for MapHost {
    fn is_canceled(&self) -> bool {
        self.reads.get() > self.canceled_after && self.canceled_after > 0
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "test".into(),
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
            home_dir: Some("/home".into()),
            desktop_dir: Some("/desk".into()),
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        match self.files.get(path) {
            Some(bytes) => Ok(FsStat {
                exists: true,
                is_dir: false,
                is_file: true,
                size: bytes.len() as u64,
                modified_ms: 1,
            }),
            None => Ok(FsStat {
                exists: false,
                is_dir: false,
                is_file: false,
                size: 0,
                modified_ms: 0,
            }),
        }
    }

    fn fs_read_chunk(&self, path: &str, offset: u64, len: u32) -> Result<Vec<u8>, String> {
        self.reads.set(self.reads.get() + 1);
        if self.is_canceled() {
            return Err("cancelled".into());
        }
        let bytes = self.files.get(path).ok_or_else(|| "missing".to_owned())?;
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        if start >= bytes.len() {
            return Ok(Vec::new());
        }
        let end = (start + len as usize).min(bytes.len());
        Ok(bytes[start..end].to_vec())
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| "missing".to_owned())
    }
}

fn query(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 20,
    }
}

fn host_with(path: &str, bytes: &[u8]) -> MapHost {
    let mut files = HashMap::new();
    files.insert(path.to_owned(), bytes.to_vec());
    MapHost {
        files,
        canceled_after: 0,
        reads: std::cell::Cell::new(0),
        selected: vec![path.to_owned()],
    }
}

#[test]
fn hashes_text_and_round_trips_base64() {
    let host = host_with("/tmp/a.txt", b"hi");
    let rows = query_with(&host, &query(Some("hash"), "abc")).unwrap();
    let sha = digest_bytes(b"abc").sha256;
    assert_eq!(rows[0].title, sha);
    assert_eq!(rows[0].subtitle, "SHA-256");
    assert!(rows.iter().any(|row| row.subtitle == "MD5"));
    assert!(rows.iter().any(|row| row.subtitle == "BLAKE2b-256"));
    assert!(rows.iter().any(|row| row.subtitle == "SM3"));

    let encoded = encode_base64(b"hi", false);
    assert_eq!(encoded, "aGk=");
    assert_eq!(decode_base64(&encoded).as_deref(), Some(&b"hi"[..]));
    let url = encode_base64(&[0xfb, 0xff], true);
    assert!(!url.contains('+') && !url.contains('/'));
    let decoded = query_with(&host, &query(Some("b64"), &encoded)).unwrap();
    assert_eq!(decoded[0].title, "hi");
}

#[test]
fn streams_file_and_matches_checksum() {
    let bytes = b"spark-hash";
    let host = host_with("/work/file.bin", bytes);
    let digest = digest_bytes(bytes);
    assert!(is_checksum_hex(&digest.sha256));
    let rows = query_with(
        &host,
        &query(Some("hash"), &format!("/work/file.bin {}", digest.md5)),
    )
    .unwrap();
    assert!(rows[0].title.contains("MD5"));
    assert_eq!(rows[0].badge.as_deref(), Some("Match"));
    assert!(host.reads.get() >= 1);

    let outcome = execute_with(&host, "compute-sha256", "/work/file.bin").unwrap();
    assert_eq!(outcome.copy_text.as_deref(), Some(digest.sha256.as_str()));
    assert!(outcome.close_launcher);

    let matched = query_with(&host, &query(None, &digest.sha1)).unwrap();
    assert!(
        matched
            .iter()
            .any(|row| row.badge.as_deref() == Some("Match"))
    );
    assert_eq!(matched[0].primary_action.kind, ActionKind::CopyText);
}

#[test]
fn cancel_checked_between_chunks() {
    let host = MapHost {
        files: HashMap::from([("/big".into(), vec![1_u8; 70_000])]),
        canceled_after: 1,
        reads: std::cell::Cell::new(0),
        selected: Vec::new(),
    };
    let err = query_with(&host, &query(Some("hash"), "/big")).unwrap_err();
    assert_eq!(err, "cancelled");
}
