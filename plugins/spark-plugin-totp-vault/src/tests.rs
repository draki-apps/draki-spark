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
        if path != "/cfg/totp_vault.enc.json" {
            return Err(format!("outside allowed_paths: {path}"));
        }
        assert!(owner_only);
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

fn query(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: match trigger {
            Some(tr) if terms.is_empty() => tr.into(),
            Some(tr) => format!("{tr} {terms}"),
            None => terms.into(),
        },
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 8,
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
fn setup_query_creates_vault_and_filters_unlocked_accounts() {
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

    // `otp setup <password>` parses the master password without leaking it into UI text.
    let setup_rows = super::guest::query_with(&host, &query(Some("otp"), "setup correct horse"))
        .expect("setup query");
    assert_eq!(setup_rows.len(), 1);
    assert_eq!(setup_rows[0].primary_action.id, "setup");
    assert_eq!(setup_rows[0].primary_action.target, "correct horse");
    assert!(!setup_rows[0].title.contains("correct horse"));
    assert!(!setup_rows[0].subtitle.contains("correct horse"));
    super::actions::execute_with(
        &host,
        &setup_rows[0].primary_action.id,
        &setup_rows[0].primary_action.target,
    )
    .expect("setup vault");

    super::actions::execute_with(
        &host,
        "add",
        "otpauth://totp/GitHub:ada?secret=JBSWY3DPEHPK3PXP&issuer=GitHub",
    )
    .unwrap();
    super::actions::execute_with(
        &host,
        "add",
        "otpauth://totp/GitLab:pwc-team?secret=GEZDGNBVGY3TQOJQ&issuer=GitLab",
    )
    .unwrap();

    // Empty `otp` lists both accounts with the active browser site ranked first.
    let items = super::guest::query_with(&host, &query(Some("otp"), "")).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items[0].title.starts_with("GitHub · ada"));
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

    // Typed query filters unlocked accounts, and `otp pwc` is NOT hijacked by `pw`.
    let filtered = super::guest::query_with(&host, &query(Some("otp"), "gitlab")).unwrap();
    assert_eq!(filtered.len(), 1);
    assert!(filtered[0].title.starts_with("GitLab · pwc-team"));

    let pwc_account = super::guest::query_with(&host, &query(Some("otp"), "pwc")).unwrap();
    assert_eq!(pwc_account.len(), 1);
    assert!(pwc_account[0].title.starts_with("GitLab · pwc-team"));

    let none = super::guest::query_with(&host, &query(Some("otp"), "zzz-unmatched")).unwrap();
    assert!(none.is_empty());

    // Global keyword `otp` lists accounts rather than filtering by the word "otp".
    let global_otp = super::guest::query_with(&host, &query(None, "otp")).unwrap();
    assert_eq!(global_otp.len(), 2);
}

#[test]
fn pw_and_ed25519_respect_word_boundaries_and_allowed_paths() {
    let host = VaultHost {
        files: std::sync::Mutex::new(HashMap::new()),
        secrets: std::sync::Mutex::new(HashMap::new()),
        now: 1_700_000_000_000,
        browser: None,
    };

    for non_match in ["pwd", "pwsh", "pwc", "ed25519x"] {
        let rows = super::guest::query_with(&host, &query(None, non_match)).unwrap();
        assert!(rows.is_empty(), "`{non_match}` must not wake pw/ed25519");
    }

    let pw_global = super::guest::query_with(&host, &query(None, "pw")).unwrap();
    assert_eq!(pw_global.len(), 3);
    let pw_triggered = super::guest::query_with(&host, &query(Some("pw"), "32")).unwrap();
    assert_eq!(pw_triggered.len(), 3);
    assert_eq!(pw_triggered[0].primary_action.target.len(), 32);

    let ssh_rows =
        super::guest::query_with(&host, &query(Some("ed25519"), "dev@workstation")).unwrap();
    assert_eq!(ssh_rows.len(), 1);
    let outcome = super::actions::execute_with(
        &host,
        &ssh_rows[0].primary_action.id,
        &ssh_rows[0].primary_action.target,
    )
    .expect("ssh key without writing outside allowed_paths");
    let copied = outcome.copy_text.expect("copied public key");
    assert!(copied.starts_with("ssh-ed25519 "));
    assert!(copied.ends_with(" dev@workstation"));
    assert!(host.files.lock().unwrap().is_empty());

    let key = generate_ed25519("spark").unwrap();
    assert!(key.public_line.starts_with("ssh-ed25519 "));
    assert!(key.fingerprint.starts_with("SHA256:"));
    assert!(key.private_pem.contains("OPENSSH PRIVATE KEY"));
}
