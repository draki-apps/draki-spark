use std::cell::Cell;

use spark_plugin_guest::{ActiveContext, FsStat, HostApi, QueryInput};

use super::items::{execute_with, preview_path, query_with};
use super::model::{decode_jwt, inspect_cert_bytes};

struct Host {
    files: Vec<(String, Vec<u8>)>,
    oversized: Vec<(String, u64)>,
    now_ms: u64,
    selected: Vec<String>,
    read_calls: Cell<u32>,
}

impl Host {
    fn new(files: Vec<(String, Vec<u8>)>, now_ms: u64, selected: Vec<String>) -> Self {
        Self {
            files,
            oversized: Vec::new(),
            now_ms,
            selected,
            read_calls: Cell::new(0),
        }
    }
}

impl HostApi for Host {
    fn now_unix_ms(&self) -> u64 {
        self.now_ms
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
            home_dir: None,
            desktop_dir: None,
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        if let Some((_, size)) = self.oversized.iter().find(|(name, _)| name == path) {
            return Ok(FsStat {
                exists: true,
                is_dir: false,
                is_file: true,
                size: *size,
                modified_ms: 1,
            });
        }
        let found = self.files.iter().find(|(name, _)| name == path);
        Ok(match found {
            Some((_, bytes)) => FsStat {
                exists: true,
                is_dir: false,
                is_file: true,
                size: bytes.len() as u64,
                modified_ms: 1,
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
        self.read_calls.set(self.read_calls.get() + 1);
        self.files
            .iter()
            .find(|(name, _)| name == path)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| format!("cannot open {path}"))
    }
}

fn input(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 10,
    }
}

fn b64url(data: &[u8]) -> String {
    const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut index = 0;
    while index + 3 <= data.len() {
        let n =
            ((data[index] as u32) << 16) | ((data[index + 1] as u32) << 8) | data[index + 2] as u32;
        for shift in [18, 12, 6, 0] {
            out.push(ALPHA[((n >> shift) & 63) as usize] as char);
        }
        index += 3;
    }
    let rest = &data[index..];
    if rest.len() == 1 {
        let n = (rest[0] as u32) << 16;
        out.push(ALPHA[((n >> 18) & 63) as usize] as char);
        out.push(ALPHA[((n >> 12) & 63) as usize] as char);
    } else if rest.len() == 2 {
        let n = ((rest[0] as u32) << 16) | ((rest[1] as u32) << 8);
        for shift in [18, 12, 6] {
            out.push(ALPHA[((n >> shift) & 63) as usize] as char);
        }
    }
    out
}

#[test]
fn decodes_jwt_claims_and_copies_payload() {
    let token = format!(
        "{}.{}.sig",
        b64url(br#"{"alg":"HS256","typ":"JWT"}"#),
        b64url(br#"{"sub":"1234567890","name":"John Doe","iat":1516239022}"#)
    );
    let decoded = decode_jwt(&token, 1_516_239_022).unwrap();
    assert_eq!(decoded.alg, "HS256");
    assert_eq!(decoded.sub.as_deref(), Some("1234567890"));
    let host = Host::new(Vec::new(), 1_516_239_022_000, Vec::new());
    let items = query_with(&host, &input(Some("jwt"), &token)).unwrap();
    assert!(
        items[0]
            .preview_text
            .as_deref()
            .unwrap()
            .contains("### Payload")
    );
    let outcome = execute_with(&host, "copy", &items[0].primary_action.target).unwrap();
    assert!(outcome.copy_text.unwrap().contains("John Doe"));
}

#[test]
fn handles_base64_padding_std_alphabet_bearer_float_exp_nbf_and_extreme_dates() {
    // Standard base64 (`+`/`/`) with partial `=` padding, uppercase `BEARER`, and wrapped newline.
    let header = b64url(br#"{"alg":"RS256","typ":"JWT"}"#);
    let mut payload = b64url(br#"{"sub":"u?a>b","exp":1700003600.75,"nbf":1700000100.0}"#);
    if matches!(payload.len() % 4, 2 | 3) {
        payload.push('=');
    }
    let wrapped = format!("  BEARER   {header}.\n{payload}.a+b/cw==  ");

    // Before `nbf`: badge is `Not yet valid` and countdown shows `Valid in 1m`.
    let before_nbf = decode_jwt(&wrapped, 1_700_000_000).unwrap();
    assert_eq!(before_nbf.badge, "Not yet valid");
    assert_eq!(before_nbf.expiry, "Valid in 1m");

    // Between `nbf` and float `exp`: badge is `Valid`, `Expires in 1h`.
    let active = decode_jwt(&wrapped, 1_700_000_100).unwrap();
    assert_eq!(active.badge, "Valid");
    assert_eq!(active.exp, Some(1_700_003_600));
    assert!(active.expiry.starts_with("Expires in"));

    // Past float `exp`: badge is `Expired` (not silently ignored as `No expiry`).
    let expired = decode_jwt(&wrapped, 1_700_003_660).unwrap();
    assert_eq!(expired.badge, "Expired");
    assert_eq!(expired.expiry, "Expired 1m ago");

    // Empty signature (`header.payload.`) is flagged as unsigned even if header claims HS256.
    let empty_sig = format!("{header}.{}.", b64url(br#"{"sub":"u1"}"#));
    let unsigned = decode_jwt(&empty_sig, 1_700_000_000).unwrap();
    assert!(unsigned.unsigned);
    assert_eq!(unsigned.badge, "Unsigned");

    // Extreme timestamps (`i64::MIN` / `i64::MAX`) never panic or overflow.
    let extreme = format!(
        "{header}.{}.sig",
        b64url(br#"{"exp":-9223372036854775808,"iat":9223372036854775807}"#)
    );
    let safe = decode_jwt(&extreme, 1_700_000_000).unwrap();
    assert_eq!(safe.badge, "Expired");
    assert!(safe.iat_text.as_deref().unwrap().starts_with("unix:"));
}

#[test]
fn malformed_jwt_under_trigger_shows_decode_error_instead_of_cert_fallback() {
    let pem = sample_pem();
    let host = Host::new(
        vec![("/work/leaf.pem".into(), pem.into_bytes())],
        1_800_000_000_000,
        vec!["/work/leaf.pem".into()],
    );
    let items = query_with(&host, &input(Some("jwt"), "eyJnot_valid.broken.token")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Unable to decode JWT");
    assert_eq!(host.read_calls.get(), 0);
}

#[test]
fn previews_selected_pem_guards_4mib_and_redacts_paths() {
    let pem = sample_pem();
    let mut with_prelude = b"subject=/CN=\xff\xfeleaf\n".to_vec();
    with_prelude.extend_from_slice(pem.as_bytes());

    let mut host = Host::new(
        vec![
            ("/work/leaf.pem".into(), with_prelude.clone()),
            ("/work/second.crt".into(), pem.as_bytes().to_vec()),
            ("/secret/dir/broken.cer".into(), b"not-a-cert".to_vec()),
        ],
        1_800_000_000_000,
        vec![
            "/work/leaf.pem".into(),
            "/work/second.crt".into(),
            "/secret/dir/huge.der".into(),
            "/secret/dir/broken.cer".into(),
        ],
    );
    host.oversized
        .push(("/secret/dir/huge.der".into(), 4 * 1024 * 1024 + 1));

    let doc = preview_path(&host, "/work/leaf.pem").unwrap().unwrap();
    assert!(doc.markdown.contains("SHA-256"));
    assert_eq!(doc.kind, "certificate");
    assert!(
        preview_path(&host, "/secret/dir/huge.der")
            .unwrap()
            .is_none()
    );

    host.read_calls.set(0);
    let items = query_with(&host, &input(Some("cert"), "")).unwrap();
    assert_eq!(items.len(), 4);
    // Only the 3 within-limit files are read; the >4 MiB file is rejected via fs_stat alone!
    assert_eq!(host.read_calls.get(), 3);
    // Distinct IDs across multiple selected certs.
    assert_ne!(items[0].id, items[1].id);
    // Full directory `/secret/dir/` is never leaked into UI error subtitles.
    for item in &items {
        assert!(
            !item.subtitle.contains("/secret/dir/"),
            "leaked path in subtitle: {}",
            item.subtitle
        );
    }

    let summary = inspect_cert_bytes(&with_prelude, 1_800_000_000).unwrap();
    assert!(summary.fingerprint_sha256.contains(':'));
    assert!(!summary.pem.is_empty());
    assert!(inspect_cert_bytes(b"", 1_800_000_000).is_err());
}

fn sample_pem() -> String {
    use crown::pki::asn1::Asn1Time;
    use crown::x509::{
        CertificateBuilder, Name, PrivateKeyInfo, SignatureAlgorithm, SubjectPublicKeyInfo,
    };

    struct SeqRng(u8);
    impl crown::rng::CryptoRng for SeqRng {
        fn try_fill_bytes(&mut self, out: &mut [u8]) -> crown::error::CryptoResult<()> {
            for byte in out {
                *byte = self.0;
                self.0 = self.0.wrapping_add(1);
            }
            Ok(())
        }
    }
    let mut body = vec![
        0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 32,
    ];
    body.extend_from_slice(&[0x11; 32]);
    let mut der = vec![0x30, body.len() as u8];
    der.extend(body);
    let info = PrivateKeyInfo::parse(&der).expect("pkcs8");
    let key = info.decode().expect("key");
    let public = key.public_key().expect("public");
    let spki = SubjectPublicKeyInfo::from_public_key(&public).expect("spki");
    CertificateBuilder::new(
        Name::from_common_name("leaf.spark.example"),
        spki,
        SignatureAlgorithm::Ed25519,
    )
    .issuer(Name::from_common_name("ca.spark.example"))
    .serial(vec![0x0a, 0x1b])
    .validity(
        Asn1Time::from_unix(1_700_000_000, true),
        Asn1Time::from_unix(1_900_000_000, true),
    )
    .sign(&key, &mut SeqRng(7))
    .expect("sign")
    .to_pem()
}
