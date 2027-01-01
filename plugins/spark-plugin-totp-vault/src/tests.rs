use std::collections::HashMap;

use spark_plugin_guest::{ActiveContext, HostApi, QueryInput};

use super::crypto::{open, seal};
use super::passwords::generate_ed25519;
use super::totp::{browser_host, current_code, domain_matches, parse_otpauth};

struct VaultHost {
    files: std::sync::Mutex<HashMap<String, Vec<u8>>>,
    secrets: std::sync::Mutex<HashMap<String, (String, bool)>>,
    now: u64,
    browser: Option<String>,
}

impl HostApi for VaultHost {
    fn now_unix_ms(&self) -> u64 {
        self.now
    }
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "macos".into(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: Some("Safari".into()),
            browser_url: self.browser.clone(),
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }
    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| "missing".into())
    }
    fn fs_write_bytes(&self, path: &str, data: &[u8], owner_only: bool) -> Result<(), String> {
        assert!(owner_only || path.ends_with(".pub"));
        self.files
            .lock()
            .unwrap()
            .insert(path.to_owned(), data.to_vec());
        Ok(())
    }
    fn secret_get(&self, account: &str) -> Result<Option<String>, String> {
        Ok(self
            .secrets
            .lock()
            .unwrap()
            .get(account)
            .map(|(value, _)| value.clone()))
    }
    fn secret_set(&self, account: &str, value: &str, biometric: bool) -> Result<(), String> {
        assert!(biometric);
        self.secrets
            .lock()
            .unwrap()
            .insert(account.to_owned(), (value.to_owned(), biometric));
        Ok(())
    }
}

#[test]
fn round_trips_and_rejects_a_wrong_password() {
    let sealed = seal("correct horse", br#"{"accounts":[]}"#).unwrap();
    let opened = open("correct horse", &sealed).unwrap();
    assert_eq!(&opened[..], br#"{"accounts":[]}"#);
    assert!(open("wrong horse", &sealed).is_err());
}

#[test]
fn browser_match_boosts_and_hides_the_secret() {
    let account = parse_otpauth(
        "otpauth://totp/GitHub:ada?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&digits=6&period=30",
    )
    .unwrap();
    assert!(domain_matches("github.com", "github.com"));
    assert_eq!(
        browser_host("https://github.com/login").as_deref(),
        Some("github.com")
    );
    let (code, remaining) = current_code(&account, 1_700_000_000).unwrap();
    assert_eq!(code.len(), 7);
    assert!(remaining <= 30);
    let host = VaultHost {
        files: std::sync::Mutex::new(HashMap::new()),
        secrets: std::sync::Mutex::new(HashMap::new()),
        now: 1_700_000_000_000,
        browser: Some("https://github.com/login".into()),
    };
    super::actions::execute_with(&host, "setup", "correct horse").unwrap();
    super::actions::execute_with(
        &host,
        "add",
        "otpauth://totp/GitHub:ada?secret=JBSWY3DPEHPK3PXP&issuer=GitHub",
    )
    .unwrap();
    let items = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "otp".into(),
            trigger: Some("otp".into()),
            terms: "".into(),
            limit: 8,
        },
    )
    .unwrap();
    assert!(
        items[0]
            .badge
            .as_deref()
            .unwrap()
            .starts_with("Current Site")
    );
    assert!(items[0].score >= 3_500);
    let blob = format!("{} {}", items[0].title, items[0].subtitle);
    assert!(!blob.contains("JBSWY3DPEHPK3PXP"));
    let key = generate_ed25519("spark").unwrap();
    assert!(key.public_line.starts_with("ssh-ed25519 "));
    assert!(key.fingerprint.starts_with("SHA256:"));
    assert!(key.private_pem.contains("OPENSSH PRIVATE KEY"));
}
