use std::collections::HashMap;

use spark_plugin_guest::{ActionKind, ActiveContext, FsStat, HostApi, QueryInput};

use super::digest::{
    decode_base64, digest_bytes, encode_base64, is_checksum_hex, looks_like_base64,
};
use super::items::{execute_with, query_with};

struct MapHost {
    files: HashMap<String, Vec<u8>>,
    dirs: Vec<String>,
    stat_error: Option<String>,
    canceled_after: u32,
    reads: std::cell::Cell<u32>,
    selected: Vec<String>,
    home: String,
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
            home_dir: Some(self.home.clone()),
            desktop_dir: Some("/desk".into()),
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        if let Some(err) = &self.stat_error {
            return Err(format!("{err}: {path}"));
        }
        if self.dirs.iter().any(|dir| dir == path) {
            return Ok(FsStat {
                exists: true,
                is_dir: true,
                is_file: false,
                size: 0,
                modified_ms: 1,
            });
        }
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
        let bytes = self
            .files
            .get(path)
            .ok_or_else(|| format!("missing {path}"))?;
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
            .ok_or_else(|| format!("missing {path}"))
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
        dirs: Vec::new(),
        stat_error: None,
        canceled_after: 0,
        reads: std::cell::Cell::new(0),
        selected: vec![path.to_owned()],
        home: "/var/spark".into(),
    }
}

#[test]
fn hashes_text_and_round_trips_standard_and_unpadded_url_base64() {
    let host = host_with("/tmp/a.txt", b"hi");
    let rows = query_with(&host, &query(Some("hash"), "abc")).unwrap();
    let sha = digest_bytes(b"abc").sha256;
    assert_eq!(rows[0].title, sha);
    assert_eq!(rows[0].subtitle, "SHA-256");
    assert!(rows.iter().any(|row| row.subtitle == "MD5"));
    assert!(rows.iter().any(|row| row.subtitle == "BLAKE2b-256"));
    assert!(rows.iter().any(|row| row.subtitle == "SM3"));

    // Focused sub-command under `hash` trigger (`hash sha256 abc`).
    let focused = query_with(&host, &query(Some("hash"), "sha256 abc")).unwrap();
    assert_eq!(focused.len(), 1);
    assert_eq!(focused[0].title, sha);

    let encoded = encode_base64(b"hi", false);
    assert_eq!(encoded, "aGk=");
    assert_eq!(decode_base64(&encoded).as_deref(), Some(&b"hi"[..]));

    // Unpadded Base64url round-trip for 1-byte and 2-byte remainders.
    let url_two = encode_base64(b"hi", true);
    assert_eq!(url_two, "aGk");
    assert_eq!(decode_base64(&url_two).as_deref(), Some(&b"hi"[..]));
    let url_bin = encode_base64(&[0xfb, 0xff], true);
    assert!(!url_bin.contains('+') && !url_bin.contains('/'));
    assert_eq!(decode_base64(&url_bin).as_deref(), Some(&[0xfb, 0xff][..]));

    // Multi-byte UTF-8 Base64 decodes cleanly to Unicode text instead of "6 bytes".
    let utf8_b64 = encode_base64("你好".as_bytes(), false);
    let decoded_utf8 = query_with(&host, &query(Some("b64"), &utf8_b64)).unwrap();
    assert_eq!(decoded_utf8[0].title, "你好");

    // 4-letter plain word `b64 test` still offers Base64 encoding (`dGVzdA==`),
    // and 8-letter English words do NOT false-positive in untriggered global search.
    let plain_word = query_with(&host, &query(Some("b64"), "test")).unwrap();
    assert!(plain_word.iter().any(|row| row.title == "dGVzdA=="));
    assert!(!looks_like_base64("terminal"));
    assert!(looks_like_base64("aGVsbG8gd29ybGQ="));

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
fn supports_windows_and_tilde_paths_and_redacts_error_paths() {
    let payload = b"win-and-tilde";
    let expected_sha = digest_bytes(payload).sha256;
    let mut host = host_with("C:\\Builds\\app.exe", payload);
    host.files
        .insert("/var/spark/Downloads/pkg.tar.gz".into(), payload.to_vec());
    host.dirs.push("/secret/folder".into());

    let win_rows = query_with(&host, &query(Some("hash"), "C:\\Builds\\app.exe")).unwrap();
    assert_eq!(win_rows[0].title, expected_sha);

    let tilde_rows = query_with(
        &host,
        &query(
            Some("hash"),
            &format!("\"~/Downloads/pkg.tar.gz\" {expected_sha}"),
        ),
    )
    .unwrap();
    assert_eq!(tilde_rows[0].badge.as_deref(), Some("Match"));

    let missing = query_with(&host, &query(Some("hash"), "/secret/private/missing.bin")).unwrap();
    assert_eq!(missing[0].title, "File not found");
    assert_eq!(missing[0].subtitle, "missing.bin");
    assert!(!missing[0].subtitle.contains("/secret/private"));

    let not_file = query_with(&host, &query(Some("hash"), "/secret/folder")).unwrap();
    assert_eq!(not_file[0].title, "Not a file");
    assert_eq!(not_file[0].subtitle, "folder");

    host.stat_error = Some("permission denied".into());
    let denied = query_with(&host, &query(Some("hash"), "/secret/private/locked.bin")).unwrap();
    assert_eq!(denied[0].title, "Cannot read file");
    assert!(!denied[0].subtitle.contains("/secret/private"));
}

#[test]
fn cancel_checked_between_chunks() {
    let host = MapHost {
        files: HashMap::from([("/big".into(), vec![1_u8; 70_000])]),
        dirs: Vec::new(),
        stat_error: None,
        canceled_after: 1,
        reads: std::cell::Cell::new(0),
        selected: Vec::new(),
        home: "/var/spark".into(),
    };
    let err = query_with(&host, &query(Some("hash"), "/big")).unwrap_err();
    assert_eq!(err, "cancelled");
}
