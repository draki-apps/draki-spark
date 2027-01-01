use spark_plugin_guest::{ActiveContext, FsStat, HostApi, QueryInput};

use super::items::{execute_with, preview_path, query_with};
use super::model::{decode_jwt, inspect_cert_bytes};

struct Host {
    files: Vec<(String, Vec<u8>)>,
    now_ms: u64,
    selected: Vec<String>,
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
        self.files
            .iter()
            .find(|(name, _)| name == path)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| "missing".into())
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
    let host = Host {
        files: Vec::new(),
        now_ms: 1_516_239_022_000,
        selected: Vec::new(),
    };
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
fn previews_selected_pem_with_fingerprint() {
    let pem = sample_pem();
    let host = Host {
        files: vec![("/work/leaf.pem".into(), pem.as_bytes().to_vec())],
        now_ms: 1_800_000_000_000,
        selected: vec!["/work/leaf.pem".into()],
    };
    let doc = preview_path(&host, "/work/leaf.pem").unwrap().unwrap();
    assert!(doc.markdown.contains("SHA-256"));
    assert_eq!(doc.kind, "certificate");
    let items = query_with(&host, &input(Some("cert"), "")).unwrap();
    assert!(!items.is_empty());
    let summary = inspect_cert_bytes(pem.as_bytes(), 1_800_000_000).unwrap();
    assert!(summary.fingerprint_sha256.contains(':'));
    assert!(!summary.pem.is_empty());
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
