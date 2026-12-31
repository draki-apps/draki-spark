//! Encrypted TOTP vault, password generator, and Ed25519 SSH keys.
//!
//! The vault file is ciphertext only (`totp_vault.enc.json`) so it can be synced
//! over WebDAV. Master passwords never appear in titles, subtitles, previews, or toasts.

#![cfg_attr(not(test), allow(dead_code))]

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use crown::aead::{Aead, AesGcm};
use crown::core::{Update, Zeroizing};
use crown::ed25519::Ed25519PrivateKey;
use crown::hash::{Hash as DigestHash, Sha256};
use crown::otp::{try_totp, try_totp_sha256, try_totp_sha512};
use crown::password::argon2;
use crown::rng::OsRng;
use serde::{Deserialize, Serialize};
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "totp-vault",
    name: "Authenticator & Secrets",
    description: "Encrypted TOTP 2FA vault with browser auto-match, strong passwords & SSH keys",
    trigger: "otp",
    icon_key: "key",
    accent_hex: "#10B981",
    category: "Security",
    placeholder: "Search 2FA codes, otp add <uri>, pw 24, or key ed25519",
    debounce_ms: 20,
};

pub const UNLOCK_TTL: Duration = Duration::from_secs(900);

const VAULT_FILE_NAME: &str = "totp_vault.enc.json";
const VAULT_AAD: &[u8] = b"spark-totp-vault-v1";
const SCHEMA_VERSION: u32 = 1;
const ARGON2_MEMORY_KIB: u32 = 19_456;
const ARGON2_TIME: u32 = 2;
const ARGON2_THREADS: u8 = 1;
const KEY_LEN: usize = 32;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const SITE_MATCH_BOOST: i64 = 3_500;
const ACCOUNT_BASE_SCORE: i64 = 1_000;
const MIN_PASSWORD_LEN: usize = 8;
const MAX_PASSWORD_LEN: usize = 128;
const DEFAULT_PASSWORD_LEN: usize = 24;
const STAGED_TTL: Duration = Duration::from_secs(120);
#[cfg(target_os = "macos")]
const KEYCHAIN_SERVICE: &str = "dev.draki.spark.totp";
#[cfg(target_os = "macos")]
const KEYCHAIN_ACCOUNT: &str = "vault";

const GLOBAL_PHRASES: &[&str] = &[
    "otp",
    "totp",
    "2fa",
    "验证码",
    "动态码",
    "authenticator",
    "pw",
    "password gen",
    "随机密码",
    "生成密码",
    "ssh key",
    "keygen",
    "ed25519",
    "key ed25519",
];

const SITE_SHORTCUTS: &[&str] = &["code", "码", "auth"];

const OVERVIEW_KEYWORDS: &[&str] = &["otp", "totp", "2fa", "验证码", "动态码", "authenticator"];

const STRONG_UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const STRONG_LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const STRONG_DIGIT: &[u8] = b"0123456789";
const STRONG_SYMBOL: &[u8] = b"!@#$%^&*()-_=+[]{}:,.?";
const URL_SAFE_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

const DICEWARE_WORDS: &[&str] = &[
    "able", "acid", "acre", "aged", "agent", "ahead", "aim", "air", "alarm", "album", "alert",
    "alien", "alley", "amber", "anchor", "apple", "april", "arch", "arena", "argon", "armor",
    "arrow", "artist", "atlas", "atom", "audio", "autumn", "avenue", "axiom", "azure", "badge",
    "baker", "balm", "bamboo", "banjo", "barley", "basin", "beach", "beacon", "beard", "beaver",
    "berry", "birch", "blade", "blaze", "bloom", "bluff", "board", "bonus", "booth", "boulder",
    "brave", "bread", "breeze", "brick", "bridge", "bright", "brook", "brush", "cabin", "cactus",
    "camel", "canal", "candle", "canoe", "canyon", "cedar", "cello", "chain", "chalk", "charm",
    "chase", "cherry", "cider", "cipher", "cliff", "cloud", "clover", "coast", "cobalt", "cocoa",
    "comet", "copper", "coral", "cosmos", "couch", "crane", "creek", "crisp", "crown", "crystal",
    "daisy", "delta", "denim", "desert", "diary", "dune", "eagle", "earth", "ember", "falcon",
    "fable", "feather", "field", "flint", "flora", "forest", "fossil", "frost", "galaxy", "garden",
    "garlic", "ginger", "glacier", "globe", "goose", "grain", "granite", "grape", "harbor",
    "hazel", "honey", "horizon", "horse", "island", "ivory", "jade", "jelly", "jewel", "jungle",
    "kettle", "lagoon", "lantern", "lemon", "lilac", "linen", "lotus", "lunar", "maple", "marble",
    "meadow", "melon", "meteor", "mint", "mirror", "mocha", "moss", "mountain", "nectar", "needle",
    "night", "noble", "north", "nova", "oasis", "ocean", "olive", "onyx", "orbit", "orchid",
    "otter", "palace", "panda", "paper", "peach", "pebble", "pepper", "piano", "pilot", "pine",
    "pixel", "plaza", "plume", "pocket", "polar", "pond", "poppy", "prairie", "prism", "pumpkin",
    "quartz", "quiet", "rabbit", "radar", "rain", "raven", "reef", "river", "robin", "rocket",
    "saffron", "sage", "sailor", "salmon", "sand", "sapphire", "scarab", "shadow", "sierra",
    "silk", "silver", "sky", "slate", "solar", "spark", "spice", "spruce", "stone", "storm",
    "sugar", "summit", "sun", "swift", "table", "talon", "tea", "tiger", "timber", "topaz",
    "trail", "tulip", "turtle", "umbra", "valley", "velvet", "violet", "walnut", "wave", "willow",
    "wind", "winter", "wolf", "wool", "yellow", "zephyr", "zinc", "zodiac",
];

/// Public summary of a stored account. The Base32 secret is never included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotpAccountSummary {
    pub id: String,
    pub issuer: String,
    pub account: String,
    pub domains: Vec<String>,
    pub digits: u8,
    pub period: u64,
    pub algorithm: String,
}

/// Clone shares the in-memory vault via `Arc` (one unlock for every handle).
#[derive(Clone)]
pub struct TotpVaultPlugin {
    inner: Arc<Inner>,
}

struct Inner {
    config_dir: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    last_activity: Option<Instant>,
    active_browser_url: Option<String>,
    pending_uris: Vec<SecretString>,
    staged: Vec<StagedSecret>,
    ssh_keys: Vec<SshKeyMaterial>,
}

struct Session {
    key: Zeroizing<[u8; KEY_LEN]>,
    salt: Vec<u8>,
    accounts: Vec<TotpEntry>,
}

struct TotpEntry {
    id: String,
    issuer: String,
    account: String,
    domains: Vec<String>,
    secret_b32: SecretString,
    digits: u8,
    period: u64,
    algorithm: TotpAlgo,
}

struct SecretString(Zeroizing<String>);

impl SecretString {
    fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretString([REDACTED])")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StagedKind {
    Setup,
    Unlock,
    AddUri,
}

struct StagedSecret {
    id: String,
    kind: StagedKind,
    secret: SecretString,
    created: Instant,
}

struct SshKeyMaterial {
    id: String,
    seed: Zeroizing<[u8; 32]>,
    public_line: String,
    fingerprint: String,
    private_openssh: SecretString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TotpAlgo {
    Sha1,
    Sha256,
    Sha512,
}

impl TotpAlgo {
    fn as_str(self) -> &'static str {
        match self {
            Self::Sha1 => "SHA1",
            Self::Sha256 => "SHA256",
            Self::Sha512 => "SHA512",
        }
    }

    fn parse(value: &str) -> anyhow::Result<Self> {
        let compact: String = value.chars().filter(|c| *c != '-' && *c != '_').collect();
        match compact.to_ascii_uppercase().as_str() {
            "SHA1" => Ok(Self::Sha1),
            "SHA256" => Ok(Self::Sha256),
            "SHA512" => Ok(Self::Sha512),
            _ => bail!("unsupported TOTP algorithm"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedTotp {
    issuer: String,
    account: String,
    secret_b32: String,
    secret: Zeroizing<Vec<u8>>,
    digits: u8,
    period: u64,
    algorithm: TotpAlgo,
    domains: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    schema_version: u32,
    kdf: String,
    salt_b64: String,
    nonce_b64: String,
    ciphertext_b64: String,
    tag_b64: String,
}

#[derive(Serialize, Deserialize)]
struct VaultDocument {
    version: u32,
    accounts: Vec<AccountRecord>,
}

#[derive(Serialize, Deserialize)]
struct AccountRecord {
    id: String,
    issuer: String,
    account: String,
    #[serde(default)]
    domains: Vec<String>,
    secret_b32: String,
    digits: u8,
    period: u64,
    algorithm: String,
}

impl Drop for AccountRecord {
    fn drop(&mut self) {
        let secret = std::mem::take(&mut self.secret_b32);
        drop(Zeroizing::new(secret));
    }
}

struct PasswordOptions {
    strong: String,
    url_safe: String,
    passphrase: String,
    length: usize,
}

enum Intent {
    Overview,
    Setup(String),
    Unlock(String),
    Lock,
    Add(String),
    Passwords(usize),
    Ssh(String),
    Search(String),
}

impl TotpVaultPlugin {
    pub fn new(config_dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(Inner {
                config_dir,
                state: Mutex::new(State::default()),
            }),
        }
    }

    pub fn vault_file_path(&self) -> PathBuf {
        self.inner.config_dir.join(VAULT_FILE_NAME)
    }

    pub fn set_active_browser_url(&self, url: Option<String>) {
        let url = url
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        util::lock(&self.inner.state).active_browser_url = url;
    }

    pub fn matches_global_query(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() {
            return false;
        }
        if global_phrase(query) {
            return true;
        }
        self.matches_site_shortcut(query)
    }

    /// Add an `otpauth://totp/...` URI.
    ///
    /// When the vault is unlocked the account is encrypted to disk immediately.
    /// Otherwise the URI is queued and the error tells the user to `otp setup` or `otp unlock`.
    pub fn add_otpauth_uri(&self, uri: &str) -> anyhow::Result<TotpAccountSummary> {
        let parsed = parse_otpauth_uri(uri)?;
        let mut state = util::lock(&self.inner.state);
        expire_session(&mut state, Instant::now());
        if state.session.is_none() {
            state.pending_uris.push(SecretString::new(uri.trim()));
            if self.vault_file_path().exists() {
                bail!(
                    "Vault is locked. The otpauth URI is queued — run `otp unlock <password>` to save it."
                );
            }
            bail!(
                "No vault yet. The otpauth URI is queued — run `otp setup <password>` to create the vault and save it."
            );
        }
        let summary = upsert_account(state.session.as_mut().context("Vault is locked")?, parsed)?;
        persist_session(
            &self.vault_file_path(),
            state.session.as_ref().context("Vault is locked")?,
        )?;
        state.last_activity = Some(Instant::now());
        Ok(summary)
    }

    pub fn setup(&self, password: &str) -> anyhow::Result<()> {
        if password.is_empty() {
            bail!("Master password cannot be empty");
        }
        let path = self.vault_file_path();
        let mut state = util::lock(&self.inner.state);
        if path.exists() {
            bail!("Vault already exists. Run `otp unlock <password>`.");
        }
        let salt = random_bytes(SALT_LEN)?;
        let key = derive_vault_key(password, &salt)?;
        let session = Session {
            key,
            salt,
            accounts: Vec::new(),
        };
        install_session(&mut state, session);
        persist_session(&path, state.session.as_ref().context("Vault is locked")?)?;
        flush_pending(&path, &mut state)?;
        Ok(())
    }

    pub fn unlock(&self, password: &str) -> anyhow::Result<()> {
        if password.is_empty() {
            bail!("Master password cannot be empty");
        }
        let path = self.vault_file_path();
        if !path.exists() {
            bail!("No vault yet. Run `otp setup <password>`.");
        }
        let bytes = std::fs::read(&path).with_context(|| format!("read {}", path.display()))?;
        let envelope: Envelope = serde_json::from_slice(&bytes).context("Vault file is damaged")?;
        let key = derive_vault_key(password, &decode_salt(&envelope)?)?;
        let session = open_with_key(&envelope, key)?;
        let mut state = util::lock(&self.inner.state);
        install_session(&mut state, session);
        flush_pending(&path, &mut state)?;
        Ok(())
    }

    pub fn lock(&self) {
        let mut state = util::lock(&self.inner.state);
        state.session = None;
        state.last_activity = None;
        state.staged.clear();
    }

    pub fn is_unlocked(&self) -> bool {
        let mut state = util::lock(&self.inner.state);
        expire_session(&mut state, Instant::now());
        state.session.is_some()
    }

    pub fn list_accounts(&self) -> anyhow::Result<Vec<TotpAccountSummary>> {
        let mut state = util::lock(&self.inner.state);
        expire_session(&mut state, Instant::now());
        let session = state.session.as_ref().context("Vault is locked")?;
        Ok(session.accounts.iter().map(summary_of).collect())
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        if !self.handles(ctx) {
            return Vec::new();
        }
        let text = query_text(ctx);
        let items = self.items_for(text);
        util::finalize(items, ctx.limit)
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            bail!("cancelled");
        }
        match action_id {
            "copy-code" => self.copy_code(payload),
            "remove" => self.remove_account(payload),
            "setup" => {
                let password = self.resolve_staged(StagedKind::Setup, payload)?;
                self.setup(password.as_str())?;
                Ok(done("Vault created", false))
            }
            "unlock" => {
                let password = self.resolve_staged(StagedKind::Unlock, payload)?;
                self.unlock(password.as_str())?;
                Ok(done("Vault unlocked", false))
            }
            "lock" => {
                self.lock();
                Ok(done("Vault locked", false))
            }
            "add" => {
                let uri = self.resolve_staged(StagedKind::AddUri, payload)?;
                let summary = self.add_otpauth_uri(uri.as_str())?;
                let label = display_label(&summary.issuer, &summary.account);
                Ok(done(format!("Added {label}"), false))
            }
            "enable-touchid" => {
                let key = self.copy_session_key()?;
                device_auth::store_key(&key)?;
                Ok(done("Touch ID unlock enabled", false))
            }
            "unlock-touchid" => {
                let key = device_auth::load_key()?;
                self.unlock_with_key(key)?;
                Ok(done("Vault unlocked", false))
            }
            "save-ssh" => self.save_ssh(payload),
            other => bail!("unsupported totp action `{other}`"),
        }
    }

    fn handles(&self, ctx: &QueryContext) -> bool {
        if let Some(trigger) = util::normalized_trigger(ctx) {
            return trigger.eq_ignore_ascii_case(META.trigger);
        }
        let raw = ctx.raw_query.trim();
        let candidate = if raw.is_empty() {
            ctx.terms.trim()
        } else {
            raw
        };
        self.matches_global_query(candidate)
    }

    fn matches_site_shortcut(&self, query: &str) -> bool {
        let mut state = util::lock(&self.inner.state);
        expire_session(&mut state, Instant::now());
        let Some(host) = state.active_browser_url.as_deref().and_then(browser_host) else {
            return false;
        };
        let Some(session) = state.session.as_ref() else {
            return false;
        };
        query_names_site(query, &host, &session.accounts)
    }

    fn items_for(&self, text: &str) -> Vec<SearchItem> {
        match parse_intent(text) {
            Intent::Setup(password) => self.setup_items(&password),
            Intent::Unlock(password) => self.unlock_items(&password),
            Intent::Lock => vec![self.lock_item()],
            Intent::Add(uri) => self.add_items(&uri),
            Intent::Passwords(length) => password_items(length),
            Intent::Ssh(comment) => self.ssh_items(&comment),
            Intent::Overview => self.account_items("", true),
            Intent::Search(needle) => self.account_items(&needle, false),
        }
    }

    fn setup_items(&self, password: &str) -> Vec<SearchItem> {
        if password.is_empty() {
            return vec![hint(
                "totp-setup-usage",
                "Create an encrypted vault",
                "otp setup <password> — the password is never shown",
                80,
                ItemAction::CompleteQuery {
                    query: "otp setup ".to_owned(),
                },
            )];
        }
        match self.stage(StagedKind::Setup, password) {
            Ok(token) => vec![hint(
                "totp-setup",
                "Create encrypted vault",
                "Press Enter to save the vault. The master password is not shown.",
                900,
                execute_action("setup", &token),
            )],
            Err(_) => vec![hint(
                "totp-setup-error",
                "Could not start vault setup",
                "Try again in a moment",
                80,
                ItemAction::CompleteQuery {
                    query: "otp setup ".to_owned(),
                },
            )],
        }
    }

    fn unlock_items(&self, password: &str) -> Vec<SearchItem> {
        if password.is_empty() {
            return vec![hint(
                "totp-unlock-usage",
                "Unlock the vault",
                "otp unlock <password> — the password is never shown",
                80,
                ItemAction::CompleteQuery {
                    query: "otp unlock ".to_owned(),
                },
            )];
        }
        match self.stage(StagedKind::Unlock, password) {
            Ok(token) => vec![hint(
                "totp-unlock",
                "Unlock vault",
                "Press Enter to unlock. The master password is not shown.",
                900,
                execute_action("unlock", &token),
            )],
            Err(_) => vec![hint(
                "totp-unlock-error",
                "Could not start unlock",
                "Try again in a moment",
                80,
                ItemAction::CompleteQuery {
                    query: "otp unlock ".to_owned(),
                },
            )],
        }
    }

    fn lock_item(&self) -> SearchItem {
        if self.is_unlocked() {
            hint(
                "totp-lock",
                "Lock vault",
                "Forget the in-memory key and codes",
                900,
                execute_action("lock", ""),
            )
        } else {
            hint(
                "totp-lock-idle",
                "Vault is already locked",
                "otp unlock <password>",
                80,
                ItemAction::CompleteQuery {
                    query: "otp unlock ".to_owned(),
                },
            )
        }
    }

    fn add_items(&self, uri: &str) -> Vec<SearchItem> {
        if uri.is_empty() {
            return vec![hint(
                "totp-add-usage",
                "Add a TOTP account",
                "otp add otpauth://totp/...",
                80,
                ItemAction::CompleteQuery {
                    query: "otp add ".to_owned(),
                },
            )];
        }
        let label = match parse_otpauth_uri(uri) {
            Ok(parsed) => display_label(&parsed.issuer, &parsed.account),
            Err(err) => {
                return vec![hint(
                    "totp-add-invalid",
                    "Could not read that otpauth URI",
                    &util::truncate_chars(&err.to_string(), 160),
                    80,
                    ItemAction::CompleteQuery {
                        query: "otp add ".to_owned(),
                    },
                )];
            }
        };
        match self.stage(StagedKind::AddUri, uri) {
            Ok(token) => vec![hint(
                "totp-add",
                &format!("Add {label}"),
                "Press Enter to store it in the encrypted vault",
                900,
                execute_action("add", &token),
            )],
            Err(_) => vec![hint(
                "totp-add-error",
                "Could not stage that account",
                "Try the otpauth URI again",
                80,
                ItemAction::CompleteQuery {
                    query: "otp add ".to_owned(),
                },
            )],
        }
    }

    fn ssh_items(&self, comment: &str) -> Vec<SearchItem> {
        let comment = clean_comment(comment);
        match generate_ed25519(&comment) {
            Ok(material) => {
                let public_line = material.public_line.clone();
                let fingerprint = material.fingerprint.clone();
                let id = material.id.clone();
                self.remember_ssh(material);
                vec![draft(
                    format!("totp-ssh:{id}"),
                    format!("Ed25519 SSH key · {comment}"),
                    &fingerprint,
                    Some(public_line.clone()),
                    Some("SSH".to_owned()),
                    2_400,
                    ItemAction::CopyText { text: public_line },
                    vec![util::named(
                        "save-ssh",
                        "Save to ~/.ssh",
                        "",
                        execute_action("save-ssh", &id),
                    )],
                )]
            }
            Err(_) => vec![hint(
                "totp-ssh-error",
                "Could not generate an SSH key",
                "Try again in a moment",
                80,
                ItemAction::CompleteQuery {
                    query: "otp key ed25519 ".to_owned(),
                },
            )],
        }
    }

    fn account_items(&self, needle: &str, overview: bool) -> Vec<SearchItem> {
        let mut state = util::lock(&self.inner.state);
        expire_session(&mut state, Instant::now());
        let host = state.active_browser_url.as_deref().and_then(browser_host);
        let now = now_secs();
        let mut items = Vec::new();
        let mut touched = false;
        if let Some(session) = state.session.as_ref() {
            let mut scorer = util::Scorer::new(needle);
            for entry in &session.accounts {
                let domain_blob = entry.domains.join(" ");
                let fields = [
                    entry.issuer.as_str(),
                    entry.account.as_str(),
                    domain_blob.as_str(),
                ];
                let host_match = host
                    .as_deref()
                    .is_some_and(|host| entry_matches_host(entry, host));
                let matched = scorer.score(&fields);
                if matched.is_none() && !host_match && !overview && !needle.is_empty() {
                    continue;
                }
                let mut score = matched.unwrap_or(1) + ACCOUNT_BASE_SCORE;
                if host_match {
                    score += SITE_MATCH_BOOST;
                }
                match account_row(entry, now, score, host_match) {
                    Ok(item) => items.push(item),
                    Err(_) => items.push(hint(
                        &format!("totp-error:{}", entry.id),
                        &display_label(&entry.issuer, &entry.account),
                        "Could not compute a code for this account",
                        score,
                        execute_action("copy-code", &entry.id),
                    )),
                }
            }
            touched = true;
        }
        if touched {
            state.last_activity = Some(Instant::now());
        }
        if overview || items.is_empty() {
            items.extend(self.status_hints(&state));
        }
        items
    }

    fn status_hints(&self, state: &State) -> Vec<SearchItem> {
        let mut items = Vec::new();
        let unlocked = state.session.is_some();
        let exists = self.vault_file_path().exists();
        if unlocked {
            items.push(hint(
                "totp-lock-hint",
                "Lock vault",
                "otp lock",
                40,
                execute_action("lock", ""),
            ));
            if cfg!(target_os = "macos") {
                items.push(hint(
                    "totp-touch-enable",
                    "Enable Touch ID unlock",
                    "Store the vault key in Keychain after a Touch ID prompt",
                    30,
                    execute_action("enable-touchid", ""),
                ));
            }
        } else if exists {
            items.push(hint(
                "totp-locked-hint",
                "Vault is locked",
                "otp unlock <password>",
                60,
                ItemAction::CompleteQuery {
                    query: "otp unlock ".to_owned(),
                },
            ));
            if cfg!(target_os = "macos") {
                items.push(hint(
                    "totp-touch-unlock",
                    "Unlock with Touch ID",
                    "Touch ID, Apple Watch, or your Mac login password",
                    70,
                    execute_action("unlock-touchid", ""),
                ));
            }
        } else {
            items.push(hint(
                "totp-new-hint",
                "Create an encrypted vault",
                "otp setup <password>",
                60,
                ItemAction::CompleteQuery {
                    query: "otp setup ".to_owned(),
                },
            ));
        }
        items.push(hint(
            "totp-pw-hint",
            "Generate a strong password",
            "otp pw 24",
            20,
            ItemAction::CompleteQuery {
                query: "otp pw ".to_owned(),
            },
        ));
        items.push(hint(
            "totp-ssh-hint",
            "Generate an Ed25519 SSH key",
            "otp key ed25519",
            10,
            ItemAction::CompleteQuery {
                query: "otp key ed25519 ".to_owned(),
            },
        ));
        items
    }

    fn stage(&self, kind: StagedKind, secret: &str) -> anyhow::Result<String> {
        let mut state = util::lock(&self.inner.state);
        let now = Instant::now();
        purge_staged(&mut state, now);
        let id = random_id()?;
        state.staged.push(StagedSecret {
            id: id.clone(),
            kind,
            secret: SecretString::new(secret),
            created: now,
        });
        if state.staged.len() > 16 {
            state.staged.remove(0);
        }
        Ok(id)
    }

    fn resolve_staged(&self, kind: StagedKind, payload: &str) -> anyhow::Result<SecretString> {
        let mut state = util::lock(&self.inner.state);
        purge_staged(&mut state, Instant::now());
        let Some(index) = state
            .staged
            .iter()
            .position(|staged| staged.id == payload && staged.kind == kind)
        else {
            bail!("That action expired. Enter it again.");
        };
        Ok(state.staged.swap_remove(index).secret)
    }

    fn copy_code(&self, id: &str) -> anyhow::Result<PluginActionOutcome> {
        let mut state = util::lock(&self.inner.state);
        expire_session(&mut state, Instant::now());
        let session = state.session.as_ref().context("Vault is locked")?;
        let entry = session
            .accounts
            .iter()
            .find(|entry| entry.id == id)
            .context("That account is no longer in the vault")?;
        let now = now_secs();
        let raw = current_raw_code(entry, now)?;
        state.last_activity = Some(Instant::now());
        Ok(PluginActionOutcome {
            close_launcher: true,
            toast: Some("Copied".to_owned()),
            copy_text: Some(raw),
            ..PluginActionOutcome::default()
        })
    }

    fn remove_account(&self, id: &str) -> anyhow::Result<PluginActionOutcome> {
        let path = self.vault_file_path();
        let mut state = util::lock(&self.inner.state);
        expire_session(&mut state, Instant::now());
        let session = state.session.as_mut().context("Vault is locked")?;
        let before = session.accounts.len();
        session.accounts.retain(|entry| entry.id != id);
        if session.accounts.len() == before {
            bail!("That account is no longer in the vault");
        }
        persist_session(&path, session)?;
        state.last_activity = Some(Instant::now());
        Ok(done("Account removed", false))
    }

    fn copy_session_key(&self) -> anyhow::Result<Zeroizing<[u8; KEY_LEN]>> {
        let mut state = util::lock(&self.inner.state);
        expire_session(&mut state, Instant::now());
        let session = state.session.as_ref().context("Vault is locked")?;
        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        key.copy_from_slice(&session.key[..]);
        state.last_activity = Some(Instant::now());
        Ok(key)
    }

    fn unlock_with_key(&self, key: Zeroizing<[u8; KEY_LEN]>) -> anyhow::Result<()> {
        let path = self.vault_file_path();
        if !path.exists() {
            bail!("No vault yet. Run `otp setup <password>`.");
        }
        let bytes = std::fs::read(&path).with_context(|| format!("read {}", path.display()))?;
        let envelope: Envelope = serde_json::from_slice(&bytes).context("Vault file is damaged")?;
        let session =
            open_with_key(&envelope, key).context("Touch ID key does not match this vault")?;
        let mut state = util::lock(&self.inner.state);
        install_session(&mut state, session);
        flush_pending(&path, &mut state)?;
        Ok(())
    }

    fn remember_ssh(&self, material: SshKeyMaterial) {
        let mut state = util::lock(&self.inner.state);
        state.ssh_keys.push(material);
        if !(state.ssh_keys.len() > 8) {
            return;
        }
        state.ssh_keys.remove(0);
    }

    fn save_ssh(&self, id: &str) -> anyhow::Result<PluginActionOutcome> {
        let state = util::lock(&self.inner.state);
        let material = state
            .ssh_keys
            .iter()
            .find(|material| material.id == id)
            .context("That SSH key expired. Generate it again.")?;
        let home = dirs::home_dir().context("home directory is unavailable")?;
        let saved = save_ssh_keypair(&home.join(".ssh"), material)?;
        Ok(done(
            format!("Saved SSH key to {}", util::shorten_path(&saved.0)),
            true,
        ))
    }
}

impl BuiltinPlugin for TotpVaultPlugin {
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

fn install_session(state: &mut State, session: Session) {
    state.session = Some(session);
    state.last_activity = Some(Instant::now());
}

fn expire_session(state: &mut State, now: Instant) {
    if !(session_is_stale(state.last_activity, now)) {
        return;
    }
    state.session = None;
    state.last_activity = None;
}

fn session_is_stale(last_activity: Option<Instant>, now: Instant) -> bool {
    match last_activity {
        Some(last) => inactivity_expired(last, now, UNLOCK_TTL),
        None => true,
    }
}

fn inactivity_expired(last: Instant, now: Instant, ttl: Duration) -> bool {
    now.saturating_duration_since(last) >= ttl
}

fn purge_staged(state: &mut State, now: Instant) {
    state
        .staged
        .retain(|staged| now.saturating_duration_since(staged.created) < STAGED_TTL);
}

fn flush_pending(path: &Path, state: &mut State) -> anyhow::Result<()> {
    if state.session.is_none() || state.pending_uris.is_empty() {
        return Ok(());
    }
    let pending = std::mem::take(&mut state.pending_uris);
    for uri in pending {
        if let Ok(parsed) = parse_otpauth_uri(uri.as_str())
            && let Some(session) = state.session.as_mut()
        {
            upsert_account(session, parsed)?;
        }
    }
    if let Some(session) = state.session.as_ref() {
        persist_session(path, session)?;
    }
    Ok(())
}

fn upsert_account(session: &mut Session, parsed: ParsedTotp) -> anyhow::Result<TotpAccountSummary> {
    let secret_b32 = SecretString::new(parsed.secret_b32);
    if let Some(existing) = session.accounts.iter_mut().find(|entry| {
        entry.issuer.eq_ignore_ascii_case(&parsed.issuer)
            && entry.account.eq_ignore_ascii_case(&parsed.account)
    }) {
        existing.domains = parsed.domains;
        existing.secret_b32 = secret_b32;
        existing.digits = parsed.digits;
        existing.period = parsed.period;
        existing.algorithm = parsed.algorithm;
        return Ok(summary_of(existing));
    }
    let entry = TotpEntry {
        id: random_id()?,
        issuer: parsed.issuer,
        account: parsed.account,
        domains: parsed.domains,
        secret_b32,
        digits: parsed.digits,
        period: parsed.period,
        algorithm: parsed.algorithm,
    };
    let summary = summary_of(&entry);
    session.accounts.push(entry);
    Ok(summary)
}

fn summary_of(entry: &TotpEntry) -> TotpAccountSummary {
    TotpAccountSummary {
        id: entry.id.clone(),
        issuer: entry.issuer.clone(),
        account: entry.account.clone(),
        domains: entry.domains.clone(),
        digits: entry.digits,
        period: entry.period,
        algorithm: entry.algorithm.as_str().to_owned(),
    }
}

fn persist_session(path: &Path, session: &Session) -> anyhow::Result<()> {
    let document = VaultDocument {
        version: SCHEMA_VERSION,
        accounts: session
            .accounts
            .iter()
            .map(|entry| AccountRecord {
                id: entry.id.clone(),
                issuer: entry.issuer.clone(),
                account: entry.account.clone(),
                domains: entry.domains.clone(),
                secret_b32: entry.secret_b32.as_str().to_owned(),
                digits: entry.digits,
                period: entry.period,
                algorithm: entry.algorithm.as_str().to_owned(),
            })
            .collect(),
    };
    let mut plain = Zeroizing::new(serde_json::to_vec(&document)?);
    let nonce = random_bytes(NONCE_LEN)?;
    let cipher = AesGcm::new(session.key.as_slice())?;
    let tag = cipher.seal_in_place_separate_tag(&mut plain, &nonce, VAULT_AAD)?;
    let envelope = Envelope {
        schema_version: SCHEMA_VERSION,
        kdf: "argon2id".to_owned(),
        salt_b64: base64_encode(&session.salt),
        nonce_b64: base64_encode(&nonce),
        ciphertext_b64: base64_encode(&plain),
        tag_b64: base64_encode(&tag),
    };
    let bytes = serde_json::to_vec_pretty(&envelope)?;
    write_private_file(path, &bytes)
}

fn open_with_key(envelope: &Envelope, key: Zeroizing<[u8; KEY_LEN]>) -> anyhow::Result<Session> {
    if envelope.schema_version != SCHEMA_VERSION {
        bail!("Vault file is damaged");
    }
    if !(envelope.kdf == "argon2id" || envelope.kdf.starts_with("argon2id:")) {
        bail!("Vault file is damaged");
    }
    let salt = decode_salt(envelope)?;
    let nonce = base64_decode(&envelope.nonce_b64).context("Vault file is damaged")?;
    let tag = base64_decode(&envelope.tag_b64).context("Vault file is damaged")?;
    let mut body = base64_decode(&envelope.ciphertext_b64).context("Vault file is damaged")?;
    let cipher = AesGcm::new(key.as_slice())?;
    cipher
        .open_in_place_separate_tag(&mut body, &tag, &nonce, VAULT_AAD)
        .map_err(|err| match err {
            crown::error::CryptoError::AuthenticationFailed => {
                anyhow::anyhow!("Wrong master password")
            }
            other => anyhow::anyhow!("Vault file is damaged: {other}"),
        })?;
    let mut body = Zeroizing::new(body);
    let document: VaultDocument = serde_json::from_slice(&body).context("Vault file is damaged")?;
    body.zeroize();
    let mut accounts = Vec::with_capacity(document.accounts.len());
    for record in document.accounts {
        let algorithm = TotpAlgo::parse(&record.algorithm)?;
        if !(6..=10).contains(&record.digits) || record.period == 0 {
            bail!("Vault file is damaged");
        }
        accounts.push(TotpEntry {
            id: record.id.clone(),
            issuer: record.issuer.clone(),
            account: record.account.clone(),
            domains: record.domains.clone(),
            secret_b32: SecretString::new(&record.secret_b32),
            digits: record.digits,
            period: record.period,
            algorithm,
        });
    }
    Ok(Session {
        key,
        salt,
        accounts,
    })
}

fn decode_salt(envelope: &Envelope) -> anyhow::Result<Vec<u8>> {
    let salt = base64_decode(&envelope.salt_b64).context("Vault file is damaged")?;
    if salt.len() < 8 {
        bail!("Vault file is damaged");
    }
    Ok(salt)
}

fn derive_vault_key(password: &str, salt: &[u8]) -> anyhow::Result<Zeroizing<[u8; KEY_LEN]>> {
    // `crown::password` is the public path of the password_hash module
    // (`crown::password_hash` is crate-private). Argon2id uses the OWASP
    // interactive minimum: m=19456 KiB, t=2, p=1, producing a 32-byte key.
    let derived = argon2::id_key(
        password.as_bytes(),
        salt,
        ARGON2_TIME,
        ARGON2_MEMORY_KIB,
        ARGON2_THREADS,
        KEY_LEN as u32,
    )?;
    if derived.len() != KEY_LEN {
        drop(Zeroizing::new(derived));
        bail!("unexpected derived key length");
    }
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&derived);
    drop(Zeroizing::new(derived));
    Ok(key)
}

fn random_bytes(len: usize) -> anyhow::Result<Vec<u8>> {
    let mut bytes = vec![0u8; len];
    OsRng.try_fill_bytes(&mut bytes)?;
    Ok(bytes)
}

fn random_id() -> anyhow::Result<String> {
    let bytes = random_bytes(16)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn write_private_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(VAULT_FILE_NAME);
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    let write_result = (|| -> anyhow::Result<()> {
        let mut options = OpenOptions::new();
        options.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp)
            .with_context(|| format!("write {}", tmp.display()))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err).with_context(|| format!("rename into {}", path.display()));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

fn current_raw_code(entry: &TotpEntry, now: u64) -> anyhow::Result<String> {
    let mut secret = decode_base32(entry.secret_b32.as_str())?;
    let code = compute_totp(
        &secret,
        entry.algorithm,
        now,
        entry.period,
        entry.digits as usize,
    );
    drop(Zeroizing::new(std::mem::take(&mut secret)));
    Ok(raw_digits(code?, entry.digits as usize))
}

fn account_row(
    entry: &TotpEntry,
    now: u64,
    score: i64,
    host_match: bool,
) -> anyhow::Result<SearchItem> {
    let raw = current_raw_code(entry, now)?;
    let pretty = format_code(&raw);
    let remaining = remaining_seconds(now, entry.period);
    let label = display_label(&entry.issuer, &entry.account);
    let badge = if host_match {
        format!("Current Site · {remaining}s")
    } else {
        format!("{remaining}s")
    };
    Ok(draft(
        format!("totp:{}", entry.id),
        format!("{label}  {pretty}"),
        &format!(
            "{} · {} · {}s",
            if entry.account.is_empty() {
                entry.issuer.as_str()
            } else {
                entry.account.as_str()
            },
            entry.algorithm.as_str(),
            entry.period
        ),
        None,
        Some(badge),
        score,
        execute_action("copy-code", &entry.id),
        vec![util::named(
            "remove",
            "Remove",
            "",
            execute_action("remove", &entry.id),
        )],
    ))
}

fn compute_totp(
    secret: &[u8],
    algorithm: TotpAlgo,
    time: u64,
    step: u64,
    digits: usize,
) -> anyhow::Result<u32> {
    if !(6..=10).contains(&digits) || step == 0 {
        bail!("invalid TOTP parameters");
    }
    let result = match algorithm {
        TotpAlgo::Sha1 => try_totp(secret, time, step, digits, 0),
        TotpAlgo::Sha256 => try_totp_sha256(secret, time, step, digits, 0),
        TotpAlgo::Sha512 => try_totp_sha512(secret, time, step, digits, 0),
    };
    result.map_err(|err| anyhow::anyhow!("totp failed: {err}"))
}

fn raw_digits(code: u32, digits: usize) -> String {
    format!("{code:0digits$}")
}

fn format_code(raw: &str) -> String {
    let split = match raw.len() {
        6 => 3,
        8 => 4,
        length if length >= 2 => length / 2,
        _ => return raw.to_owned(),
    };
    format!("{} {}", &raw[..split], &raw[split..])
}

fn remaining_seconds(now: u64, period: u64) -> u64 {
    if period == 0 {
        return 0;
    }
    period - (now % period)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn decode_base32(input: &str) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer: u16 = 0;
    let mut bits: u8 = 0;
    let mut saw_pad = false;
    let mut data_chars = 0usize;
    for character in input.chars() {
        if character.is_whitespace() || character == '-' {
            continue;
        }
        if character == '=' {
            saw_pad = true;
            continue;
        }
        if saw_pad {
            bail!("invalid base32 padding");
        }
        let value = base32_value(character).context("invalid base32 character")?;
        data_chars += 1;
        buffer = (buffer << 5) | u16::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1u16 << bits) - 1;
        }
    }
    if data_chars == 0 {
        bail!("empty base32 secret");
    }
    if bits > 0 && buffer != 0 {
        bail!("invalid base32 trailing bits");
    }
    Ok(out)
}

fn base32_value(character: char) -> Option<u8> {
    match character {
        'A'..='Z' => Some(character as u8 - b'A'),
        'a'..='z' => Some(character as u8 - b'a'),
        '2'..='7' => Some(character as u8 - b'2' + 26),
        _ => None,
    }
}

fn canonical_base32(secret: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let mut buffer: u64 = 0;
    let mut bits: u32 = 0;
    for byte in secret {
        buffer = (buffer << 8) | u64::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let index = ((buffer >> bits) & 0x1f) as usize;
            out.push(ALPHABET[index] as char);
        }
    }
    if bits > 0 {
        let index = ((buffer << (5 - bits)) & 0x1f) as usize;
        out.push(ALPHABET[index] as char);
    }
    out
}

fn parse_otpauth_uri(uri: &str) -> anyhow::Result<ParsedTotp> {
    let relaxed = relax_otpauth(uri);
    let url = Url::parse(relaxed.trim()).context("invalid otpauth URI")?;
    if !url.scheme().eq_ignore_ascii_case("otpauth") {
        bail!("unsupported URI scheme");
    }
    let kind = url.host_str().unwrap_or("");
    if !kind.eq_ignore_ascii_case("totp") {
        bail!("only otpauth://totp URIs are supported");
    }
    let label = percent_restore(&otpauth_label(&url));
    let mut issuer_param = String::new();
    let mut secret_raw = String::new();
    let mut digits = 6u8;
    let mut period = 30u64;
    let mut algorithm = TotpAlgo::Sha1;
    let mut extra_domains = Vec::new();
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "secret" => secret_raw = value.into_owned(),
            "issuer" => issuer_param = value.into_owned(),
            "algorithm" => algorithm = TotpAlgo::parse(&value)?,
            "digits" => {
                digits = value.parse::<u8>().context("invalid digits")?;
            }
            "period" => {
                period = value.parse::<u64>().context("invalid period")?;
            }
            "domains" | "x-domains" => extra_domains.extend(split_domains(&value)),
            _ => {}
        }
    }
    if !(6..=10).contains(&digits) {
        bail!("digits must be between 6 and 10");
    }
    if period == 0 {
        bail!("period must be greater than zero");
    }
    let (path_issuer, account) = split_label(&label);
    let issuer = if issuer_param.trim().is_empty() {
        path_issuer
    } else {
        issuer_param.trim().to_owned()
    };
    let account = if account.is_empty() {
        issuer.clone()
    } else {
        account
    };
    if issuer.is_empty() && account.is_empty() {
        bail!("otpauth URI is missing an account label");
    }
    let secret = decode_base32(&secret_raw)?;
    let secret_b32 = canonical_base32(&secret);
    let domains = dedup_domains(infer_domains(&issuer).into_iter().chain(extra_domains));
    Ok(ParsedTotp {
        issuer,
        account,
        secret_b32,
        secret: Zeroizing::new(secret),
        digits,
        period,
        algorithm,
        domains,
    })
}

fn relax_otpauth(uri: &str) -> String {
    let lower = uri.to_ascii_lowercase();
    let Some(start) = lower.find("secret=") else {
        return uri.to_owned();
    };
    let value_start = start + "secret=".len();
    let rest = &uri[value_start..];
    let value_end = rest.find('&').unwrap_or(rest.len());
    let cleaned: String = rest[..value_end]
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '-')
        .collect();
    let mut out = String::new();
    out.push_str(&uri[..value_start]);
    out.push_str(&cleaned);
    out.push_str(&rest[value_end..]);
    out
}

fn otpauth_label(url: &Url) -> String {
    let Some(segments) = url.path_segments() else {
        return String::new();
    };
    segments
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

fn percent_restore(value: &str) -> String {
    let decoded = percent_decode(value);
    decoded.replace('+', " ")
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_nibble(bytes[index + 1]), hex_nibble(bytes[index + 2]))
        {
            out.push((high << 4) | low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn split_label(label: &str) -> (String, String) {
    let label = label.trim();
    if let Some((issuer, account)) = label.split_once(':') {
        (issuer.trim().to_owned(), account.trim().to_owned())
    } else {
        (String::new(), label.to_owned())
    }
}

fn infer_domains(issuer: &str) -> Vec<String> {
    let lower = issuer.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return Vec::new();
    }
    const KNOWN: &[(&str, &str)] = &[
        ("github", "github.com"),
        ("cloudflare", "cloudflare.com"),
        ("google", "google.com"),
        ("gitlab", "gitlab.com"),
        ("microsoft", "microsoft.com"),
        ("amazon", "amazon.com"),
        ("apple", "apple.com"),
        ("slack", "slack.com"),
        ("dropbox", "dropbox.com"),
    ];
    for (needle, domain) in KNOWN {
        if lower.contains(needle) {
            return vec![(*domain).to_owned()];
        }
    }
    if lower.contains('.') && !lower.contains(' ') {
        return vec![normalize_domain(&lower)];
    }
    let slug = issuer_slug(&lower);
    if slug.is_empty() {
        Vec::new()
    } else {
        vec![format!("{slug}.com")]
    }
}

fn split_domains(value: &str) -> Vec<String> {
    value
        .split(|character: char| character == ',' || character.is_whitespace())
        .map(normalize_domain)
        .filter(|domain| !domain.is_empty())
        .collect()
}

fn dedup_domains(domains: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out = Vec::new();
    for domain in domains {
        if !domain.is_empty() && !out.iter().any(|existing: &String| existing == &domain) {
            out.push(domain);
        }
    }
    out
}

fn normalize_domain(domain: &str) -> String {
    let domain = domain
        .trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    domain.strip_prefix("www.").unwrap_or(&domain).to_owned()
}

fn issuer_slug(issuer: &str) -> String {
    issuer
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn browser_host(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = Url::parse(&with_scheme).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let host = normalize_domain(&host);
    if host.is_empty() { None } else { Some(host) }
}

fn domain_matches(host: &str, domain: &str) -> bool {
    let host = normalize_domain(host);
    let domain = normalize_domain(domain);
    !domain.is_empty() && (host == domain || host.ends_with(&format!(".{domain}")))
}

fn entry_matches_host(entry: &TotpEntry, host: &str) -> bool {
    if entry
        .domains
        .iter()
        .any(|domain| domain_matches(host, domain))
    {
        return true;
    }
    let host = normalize_domain(host);
    let label = host.split('.').next().unwrap_or(&host);
    let slug = issuer_slug(&entry.issuer);
    !slug.is_empty() && (slug == label || slug == host)
}

fn query_names_site(query: &str, host: &str, entries: &[TotpEntry]) -> bool {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() || !entries.iter().any(|entry| entry_matches_host(entry, host)) {
        return false;
    }
    if SITE_SHORTCUTS.contains(&query.as_str()) {
        return true;
    }
    let host = normalize_domain(host);
    let label = host.split('.').next().unwrap_or(&host);
    if query == host || query == label {
        return true;
    }
    entries
        .iter()
        .filter(|entry| entry_matches_host(entry, &host))
        .any(|entry| {
            entry.issuer.to_ascii_lowercase() == query
                || issuer_slug(&entry.issuer) == query
                || entry.domains.iter().any(|domain| {
                    domain == &query || domain.split('.').next() == Some(query.as_str())
                })
        })
}

fn global_phrase(query: &str) -> bool {
    let lower = query.trim().to_ascii_lowercase();
    GLOBAL_PHRASES
        .iter()
        .any(|phrase| lower == *phrase || lower.starts_with(&format!("{phrase} ")))
}

fn parse_intent(text: &str) -> Intent {
    let trimmed = text.trim();
    if trimmed.is_empty() || is_overview_keyword(trimmed) {
        return Intent::Overview;
    }
    if let Some(rest) = split_command(trimmed, &["setup"]) {
        return Intent::Setup(rest.to_owned());
    }
    if let Some(rest) = split_command(trimmed, &["unlock"]) {
        return Intent::Unlock(rest.to_owned());
    }
    if let Some(rest) = split_command(trimmed, &["lock"])
        && rest.is_empty()
    {
        return Intent::Lock;
    }
    if let Some(rest) = split_command(trimmed, &["add"]) {
        return Intent::Add(rest.to_owned());
    }
    if let Some(rest) = split_command(
        trimmed,
        &["password gen", "生成密码", "随机密码", "password", "pw"],
    ) {
        return Intent::Passwords(parse_length(rest));
    }
    if let Some(rest) = split_command(trimmed, &["key ed25519", "ssh key", "keygen", "ed25519"]) {
        return Intent::Ssh(ssh_comment(rest));
    }
    Intent::Search(trimmed.to_owned())
}

fn is_overview_keyword(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    OVERVIEW_KEYWORDS.contains(&lower.as_str())
}

fn split_command<'a>(original: &'a str, commands: &[&str]) -> Option<&'a str> {
    let lower = original.to_ascii_lowercase();
    for command in commands {
        if lower == *command {
            return Some("");
        }
        let prefix = format!("{command} ");
        if let Some(stripped) = lower.strip_prefix(&prefix) {
            let start = original.len() - stripped.len();
            return Some(original[start..].trim());
        }
    }
    None
}

fn parse_length(rest: &str) -> usize {
    let token = rest.split_whitespace().next().unwrap_or("");
    if token.is_empty() {
        return DEFAULT_PASSWORD_LEN;
    }
    match token.parse::<usize>() {
        Ok(length) => clamp_password_length(length),
        Err(_) => DEFAULT_PASSWORD_LEN,
    }
}

fn clamp_password_length(length: usize) -> usize {
    length.clamp(MIN_PASSWORD_LEN, MAX_PASSWORD_LEN)
}

fn ssh_comment(rest: &str) -> String {
    let rest = rest.trim();
    let mut parts = rest.split_whitespace();
    let first = parts.next().unwrap_or("");
    let comment = if first.is_empty() {
        String::new()
    } else if first.eq_ignore_ascii_case("ed25519") {
        parts.collect::<Vec<_>>().join(" ")
    } else {
        rest.to_owned()
    };
    clean_comment(&comment)
}

fn clean_comment(comment: &str) -> String {
    let cleaned = comment
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        "spark".to_owned()
    } else {
        cleaned
    }
}

fn password_items(length: usize) -> Vec<SearchItem> {
    let length = clamp_password_length(length);
    match generate_password_options(length) {
        Ok(options) => vec![
            password_row(
                "totp-pw-strong",
                &options.strong,
                &format!("Strong · {} characters", options.length),
                "Password",
                2_300,
            ),
            password_row(
                "totp-pw-url",
                &options.url_safe,
                &format!("URL-safe · {} characters", options.length),
                "Password",
                2_200,
            ),
            password_row(
                "totp-pw-phrase",
                &options.passphrase,
                "Passphrase · word-word-word-word-NN",
                "Passphrase",
                2_100,
            ),
        ],
        Err(_) => vec![hint(
            "totp-pw-error",
            "Could not generate passwords",
            "Try again in a moment",
            80,
            ItemAction::CompleteQuery {
                query: "otp pw ".to_owned(),
            },
        )],
    }
}

fn password_row(id: &str, value: &str, subtitle: &str, badge: &str, score: i64) -> SearchItem {
    draft(
        id.to_owned(),
        value.to_owned(),
        subtitle,
        None,
        Some(badge.to_owned()),
        score,
        ItemAction::CopyText {
            text: value.to_owned(),
        },
        Vec::new(),
    )
}

fn generate_password_options(length: usize) -> anyhow::Result<PasswordOptions> {
    let length = clamp_password_length(length);
    let mut rng = OsRng;
    let mut strong_alphabet = Vec::new();
    strong_alphabet.extend_from_slice(STRONG_UPPER);
    strong_alphabet.extend_from_slice(STRONG_LOWER);
    strong_alphabet.extend_from_slice(STRONG_DIGIT);
    strong_alphabet.extend_from_slice(STRONG_SYMBOL);
    let strong = generate_with_required(
        &mut rng,
        length,
        &strong_alphabet,
        &[STRONG_UPPER, STRONG_LOWER, STRONG_DIGIT, STRONG_SYMBOL],
    )?;
    let url_safe = generate_with_required(
        &mut rng,
        length,
        URL_SAFE_ALPHABET,
        &[STRONG_UPPER, STRONG_LOWER, STRONG_DIGIT],
    )?;
    let passphrase = memorable_passphrase(&mut rng)?;
    Ok(PasswordOptions {
        strong,
        url_safe,
        passphrase,
        length,
    })
}

fn generate_with_required(
    rng: &mut OsRng,
    length: usize,
    alphabet: &[u8],
    required: &[&[u8]],
) -> anyhow::Result<String> {
    let mut chars = Vec::with_capacity(length);
    for group in required {
        chars.push(pick_byte(rng, group)?);
    }
    while chars.len() < length {
        chars.push(pick_byte(rng, alphabet)?);
    }
    shuffle(rng, &mut chars)?;
    Ok(chars.into_iter().map(char::from).collect())
}

fn memorable_passphrase(rng: &mut OsRng) -> anyhow::Result<String> {
    let mut words = Vec::with_capacity(4);
    for _ in 0..4 {
        let index = random_index(rng, DICEWARE_WORDS.len())?;
        words.push(DICEWARE_WORDS[index]);
    }
    let number = random_index(rng, 100)?;
    Ok(format!("{}-{:02}", words.join("-"), number))
}

fn pick_byte(rng: &mut OsRng, alphabet: &[u8]) -> anyhow::Result<u8> {
    let index = random_index(rng, alphabet.len())?;
    Ok(alphabet[index])
}

fn random_index(rng: &mut OsRng, length: usize) -> anyhow::Result<usize> {
    if length == 0 {
        bail!("empty alphabet");
    }
    let length = u32::try_from(length).unwrap_or(u32::MAX);
    let zone = u32::MAX - (u32::MAX % length);
    loop {
        let mut buf = [0u8; 4];
        rng.try_fill_bytes(&mut buf)?;
        let value = u32::from_le_bytes(buf);
        if value < zone {
            return Ok((value % length) as usize);
        }
    }
}

fn shuffle(rng: &mut OsRng, chars: &mut [u8]) -> anyhow::Result<()> {
    if chars.len() < 2 {
        return Ok(());
    }
    for index in (1..chars.len()).rev() {
        let swap = random_index(rng, index + 1)?;
        chars.swap(index, swap);
    }
    Ok(())
}

fn generate_ed25519(comment: &str) -> anyhow::Result<SshKeyMaterial> {
    let comment = clean_comment(comment);
    let mut rng = OsRng;
    let private_key = Ed25519PrivateKey::generate(&mut rng)?;
    let seed = Zeroizing::new(*private_key.to_bytes());
    let public = private_key.public_key();
    let public_bytes = *public.as_bytes();
    let public_line = openssh_public_line(&public_bytes, &comment);
    let fingerprint = openssh_fingerprint(&ed25519_public_blob(&public_bytes)?)?;
    let private_openssh = SecretString::new(openssh_private_pem(&seed, &public_bytes, &comment)?);
    Ok(SshKeyMaterial {
        id: random_id()?,
        seed,
        public_line,
        fingerprint,
        private_openssh,
    })
}

fn ed25519_public_blob(public_key: &[u8; 32]) -> anyhow::Result<Vec<u8>> {
    let mut blob = ssh_bytes(b"ssh-ed25519")?;
    blob.extend(ssh_bytes(public_key)?);
    Ok(blob)
}

fn openssh_public_line(public_key: &[u8; 32], comment: &str) -> String {
    let blob = ed25519_public_blob(public_key).unwrap_or_default();
    format!("ssh-ed25519 {} {comment}", base64_encode(&blob))
}

fn openssh_fingerprint(blob: &[u8]) -> anyhow::Result<String> {
    let mut hasher = Sha256::new();
    hasher.update(blob);
    let digest = hasher.finalize();
    Ok(format!("SHA256:{}", base64_encode_unpadded(&digest)))
}

fn openssh_private_pem(
    seed: &[u8; 32],
    public_key: &[u8; 32],
    comment: &str,
) -> anyhow::Result<String> {
    let mut check = [0u8; 4];
    OsRng.try_fill_bytes(&mut check)?;
    let mut secret = Vec::new();
    secret.extend_from_slice(&check);
    secret.extend_from_slice(&check);
    secret.extend(ssh_bytes(b"ssh-ed25519")?);
    secret.extend(ssh_bytes(public_key)?);
    let mut private = Vec::with_capacity(64);
    private.extend_from_slice(seed);
    private.extend_from_slice(public_key);
    secret.extend(ssh_bytes(&private)?);
    drop(Zeroizing::new(private));
    secret.extend(ssh_bytes(comment.as_bytes())?);
    let pad_len = (8 - (secret.len() % 8)) % 8;
    for byte in 1..=pad_len {
        secret.push(byte as u8);
    }
    let public_blob = ed25519_public_blob(public_key)?;
    let mut outer = Vec::new();
    outer.extend_from_slice(b"openssh-key-v1\0");
    outer.extend(ssh_bytes(b"none")?);
    outer.extend(ssh_bytes(b"none")?);
    outer.extend(ssh_bytes(b"")?);
    outer.extend_from_slice(&1u32.to_be_bytes());
    outer.extend(ssh_bytes(&public_blob)?);
    outer.extend(ssh_bytes(&secret)?);
    drop(Zeroizing::new(secret));
    Ok(wrap_pem("OPENSSH PRIVATE KEY", &outer))
}

fn ssh_bytes(data: &[u8]) -> anyhow::Result<Vec<u8>> {
    let len = u32::try_from(data.len()).context("ssh field too large")?;
    let mut out = Vec::with_capacity(4 + data.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(data);
    Ok(out)
}

fn wrap_pem(kind: &str, body: &[u8]) -> String {
    let encoded = base64_encode(body);
    let mut out = format!("-----BEGIN {kind}-----\n");
    for chunk in encoded.as_bytes().chunks(70) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    out.push_str(&format!("-----END {kind}-----\n"));
    out
}

fn save_ssh_keypair(dir: &Path, material: &SshKeyMaterial) -> anyhow::Result<(PathBuf, PathBuf)> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let (private_path, public_path) = next_ssh_paths(dir);
    write_with_mode(
        &private_path,
        material.private_openssh.as_str().as_bytes(),
        0o600,
    )?;
    let public_body = if material.public_line.ends_with('\n') {
        material.public_line.clone()
    } else {
        format!("{}\n", material.public_line)
    };
    write_with_mode(&public_path, public_body.as_bytes(), 0o644)?;
    Ok((private_path, public_path))
}

fn next_ssh_paths(dir: &Path) -> (PathBuf, PathBuf) {
    let stems = ["id_ed25519", "id_ed25519_spark"];
    for stem in stems {
        let private_path = dir.join(stem);
        let public_path = dir.join(format!("{stem}.pub"));
        if !private_path.exists() && !public_path.exists() {
            return (private_path, public_path);
        }
    }
    let mut index = 2u32;
    loop {
        let stem = format!("id_ed25519_spark_{index}");
        let private_path = dir.join(&stem);
        let public_path = dir.join(format!("{stem}.pub"));
        if !private_path.exists() && !public_path.exists() {
            return (private_path, public_path);
        }
        index = index.saturating_add(1);
        if index > 10_000 {
            return (
                dir.join("id_ed25519_spark_extra"),
                dir.join("id_ed25519_spark_extra.pub"),
            );
        }
    }
}

fn write_with_mode(path: &Path, bytes: &[u8], mode: u32) -> anyhow::Result<()> {
    #[cfg(not(unix))]
    let _ = mode;
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("write {}", path.display()))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut index = 0;
    while index + 3 <= data.len() {
        let value =
            ((data[index] as u32) << 16) | ((data[index + 1] as u32) << 8) | data[index + 2] as u32;
        out.push(ALPHABET[((value >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((value >> 12) & 63) as usize] as char);
        out.push(ALPHABET[((value >> 6) & 63) as usize] as char);
        out.push(ALPHABET[(value & 63) as usize] as char);
        index += 3;
    }
    if index < data.len() {
        let remaining = data.len() - index;
        let mut value = (data[index] as u32) << 16;
        if remaining == 2 {
            value |= (data[index + 1] as u32) << 8;
        }
        out.push(ALPHABET[((value >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((value >> 12) & 63) as usize] as char);
        if remaining == 2 {
            out.push(ALPHABET[((value >> 6) & 63) as usize] as char);
            out.push('=');
        } else {
            out.push('=');
            out.push('=');
        }
    }
    out
}

fn base64_encode_unpadded(data: &[u8]) -> String {
    let mut encoded = base64_encode(data);
    while encoded.ends_with('=') {
        encoded.pop();
    }
    encoded
}

fn base64_decode(input: &str) -> anyhow::Result<Vec<u8>> {
    let mut chars: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if chars.is_empty() {
        return Ok(Vec::new());
    }
    if chars.len() % 4 == 1 {
        bail!("invalid base64 length");
    }
    let pad = (4 - chars.len() % 4) % 4;
    chars.extend(std::iter::repeat_n(b'=', pad));
    let mut out = Vec::with_capacity(chars.len() / 4 * 3);
    for chunk in chars.as_chunks::<4>().0 {
        let (first, second, third, fourth) = (chunk[0], chunk[1], chunk[2], chunk[3]);
        if third == b'=' && fourth != b'=' {
            bail!("invalid base64 padding");
        }
        let a = base64_value(first)?;
        let b = base64_value(second)?;
        out.push((a << 2) | (b >> 4));
        if third != b'=' {
            let c = base64_value(third)?;
            out.push((b << 4) | (c >> 2));
            if fourth != b'=' {
                let d = base64_value(fourth)?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

fn base64_value(byte: u8) -> anyhow::Result<u8> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => bail!("invalid base64"),
    }
}

fn query_text(ctx: &QueryContext) -> &str {
    if util::normalized_trigger(ctx).is_some() {
        util::search_text(ctx)
    } else {
        let raw = ctx.raw_query.trim();
        if raw.is_empty() {
            ctx.terms.trim()
        } else {
            raw
        }
    }
}

fn display_label(issuer: &str, account: &str) -> String {
    if !issuer.is_empty() {
        issuer.to_owned()
    } else if !account.is_empty() {
        account.to_owned()
    } else {
        "Account".to_owned()
    }
}

fn execute_action(action_id: &str, payload: &str) -> ItemAction {
    ItemAction::ExecutePlugin {
        plugin_id: META.id.to_owned(),
        action_id: action_id.to_owned(),
        payload: payload.to_owned(),
    }
}

fn done(toast: impl Into<String>, close: bool) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: close,
        toast: Some(toast.into()),
        ..PluginActionOutcome::default()
    }
}

fn hint(id: &str, title: &str, subtitle: &str, score: i64, primary: ItemAction) -> SearchItem {
    draft(
        id.to_owned(),
        title.to_owned(),
        subtitle,
        None,
        None,
        score,
        primary,
        Vec::new(),
    )
}

#[allow(clippy::too_many_arguments)]
fn draft(
    id: String,
    title: String,
    subtitle: &str,
    preview_text: Option<String>,
    badge: Option<String>,
    score: i64,
    primary: ItemAction,
    secondary: Vec<spark_core::NamedAction>,
) -> SearchItem {
    util::draft_item(ItemDraft {
        id,
        title,
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text,
        badge,
        score,
        primary,
        secondary,
    })
}

#[cfg(target_os = "macos")]
mod device_auth {
    use std::ffi::{CStr, c_char, c_void};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use anyhow::{Context, bail};
    use crown::core::Zeroizing;

    use super::{KEYCHAIN_ACCOUNT, KEYCHAIN_SERVICE};

    const LA_POLICY_DEVICE_OWNER_AUTHENTICATION: isize = 2;
    const RTLD_LAZY: i32 = 1;
    const BLOCK_HAS_COPY_DISPOSE: i32 = 1 << 25;
    const CF_STRING_UTF8: u32 = 0x0800_0100;
    const ERR_SEC_SUCCESS: i32 = 0;
    const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
    const SEC_ACCESS_USER_PRESENCE: usize = 1 << 0;
    const SEC_ACCESS_BIOMETRY_CURRENT_SET: usize = 1 << 3;
    const SEC_ACCESS_DEVICE_PASSCODE: usize = 1 << 4;
    const SEC_ACCESS_OR: usize = 1 << 14;

    #[cfg(target_arch = "aarch64")]
    type ObjcBool = bool;
    #[cfg(not(target_arch = "aarch64"))]
    type ObjcBool = i8;

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
    }

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        static _NSConcreteStackBlock: c_void;
        fn dlopen(filename: *const c_char, flags: i32) -> *mut c_void;
        fn _Block_copy(block: *const c_void) -> *mut c_void;
        fn _Block_release(block: *const c_void);
    }

    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFStringCreateWithCString(
            allocator: *const c_void,
            cstr: *const c_char,
            encoding: u32,
        ) -> *mut c_void;
        fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize)
        -> *const c_void;
        fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
        fn CFDataGetLength(data: *const c_void) -> isize;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecClass: *const c_void;
        static kSecClassGenericPassword: *const c_void;
        static kSecAttrService: *const c_void;
        static kSecAttrAccount: *const c_void;
        static kSecValueData: *const c_void;
        static kSecAttrAccessControl: *const c_void;
        static kSecAttrAccessibleWhenUnlockedThisDeviceOnly: *const c_void;
        static kSecReturnData: *const c_void;
        static kSecMatchLimit: *const c_void;
        static kSecMatchLimitOne: *const c_void;
        static kSecUseDataProtectionKeychain: *const c_void;
        fn SecItemAdd(attributes: *const c_void, result: *mut *const c_void) -> i32;
        fn SecItemCopyMatching(query: *const c_void, result: *mut *const c_void) -> i32;
        fn SecItemDelete(query: *const c_void) -> i32;
        fn SecAccessControlCreateWithFlags(
            allocator: *const c_void,
            protection: *const c_void,
            flags: usize,
            error: *mut *const c_void,
        ) -> *const c_void;
    }

    #[repr(C)]
    struct BlockDescriptor {
        reserved: usize,
        size: usize,
        copy: unsafe extern "C" fn(*mut c_void, *mut c_void),
        dispose: unsafe extern "C" fn(*mut c_void),
    }

    #[repr(C)]
    struct AuthBlock {
        isa: *const c_void,
        flags: i32,
        reserved: i32,
        invoke: unsafe extern "C" fn(*mut AuthBlock, ObjcBool, *mut c_void),
        descriptor: *const BlockDescriptor,
        state: *const WaitState,
    }

    struct WaitState {
        lock: Mutex<Option<bool>>,
        cv: Condvar,
    }

    struct CfRef(*const c_void);

    impl CfRef {
        fn new(ptr: *const c_void) -> Option<Self> {
            if ptr.is_null() { None } else { Some(Self(ptr)) }
        }

        fn as_ptr(&self) -> *const c_void {
            self.0
        }
    }

    impl Drop for CfRef {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) }
        }
    }

    struct OwnedWait(*const WaitState);

    impl Drop for OwnedWait {
        fn drop(&mut self) {
            if self.0.is_null() {
                return;
            }
            unsafe { drop(Arc::from_raw(self.0)) }
            self.0 = std::ptr::null();
        }
    }

    static BLOCK_DESCRIPTOR: BlockDescriptor = BlockDescriptor {
        reserved: 0,
        size: std::mem::size_of::<AuthBlock>(),
        copy: copy_wait_state,
        dispose: dispose_wait_state,
    };

    pub fn authorize() -> anyhow::Result<()> {
        unsafe { evaluate_device_owner() }
    }

    pub fn store_key(key: &[u8; 32]) -> anyhow::Result<()> {
        authorize()?;
        unsafe { delete_item()? };
        unsafe {
            let service = cf_string(KEYCHAIN_SERVICE)?;
            let account = cf_string(KEYCHAIN_ACCOUNT)?;
            let secret = cf_data(key)?;
            let access = create_access_control()?;
            let attributes = cf_dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.as_ptr()),
                (kSecAttrAccount, account.as_ptr()),
                (kSecValueData, secret.as_ptr()),
                (kSecAttrAccessControl, access.as_ptr()),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
            ])?;
            let status = SecItemAdd(attributes.as_ptr(), std::ptr::null_mut());
            if status != ERR_SEC_SUCCESS {
                bail!("Could not store the vault key in Keychain ({status})");
            }
        }
        Ok(())
    }

    pub fn load_key() -> anyhow::Result<Zeroizing<[u8; 32]>> {
        authorize()?;
        unsafe {
            let service = cf_string(KEYCHAIN_SERVICE)?;
            let account = cf_string(KEYCHAIN_ACCOUNT)?;
            let query = cf_dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.as_ptr()),
                (kSecAttrAccount, account.as_ptr()),
                (kSecReturnData, kCFBooleanTrue),
                (kSecMatchLimit, kSecMatchLimitOne),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
            ])?;
            let mut result: *const c_void = std::ptr::null();
            let status = SecItemCopyMatching(query.as_ptr(), &mut result);
            if status == ERR_SEC_ITEM_NOT_FOUND || result.is_null() {
                bail!("Touch ID unlock is not configured. Run `otp unlock <password>`.");
            }
            if status != ERR_SEC_SUCCESS {
                if !result.is_null() {
                    CFRelease(result);
                }
                bail!("Touch ID unlock is not configured. Run `otp unlock <password>`.");
            }
            let data = CfRef::new(result).context("Keychain key is unreadable")?;
            let len = CFDataGetLength(data.as_ptr());
            if len != 32 {
                bail!("Keychain key has an unexpected length");
            }
            let bytes = CFDataGetBytePtr(data.as_ptr());
            if bytes.is_null() {
                bail!("Keychain key is unreadable");
            }
            let mut key = Zeroizing::new([0u8; 32]);
            std::ptr::copy_nonoverlapping(bytes, key.as_mut_ptr(), 32);
            Ok(key)
        }
    }

    unsafe fn delete_item() -> anyhow::Result<()> {
        unsafe {
            let service = cf_string(KEYCHAIN_SERVICE)?;
            let account = cf_string(KEYCHAIN_ACCOUNT)?;
            let query = cf_dict(&[
                (kSecClass, kSecClassGenericPassword),
                (kSecAttrService, service.as_ptr()),
                (kSecAttrAccount, account.as_ptr()),
                (kSecUseDataProtectionKeychain, kCFBooleanTrue),
            ])?;
            let status = SecItemDelete(query.as_ptr());
            if status != ERR_SEC_SUCCESS && status != ERR_SEC_ITEM_NOT_FOUND {
                bail!("Could not replace the existing Keychain item ({status})");
            }
            Ok(())
        }
    }

    unsafe fn create_access_control() -> anyhow::Result<CfRef> {
        unsafe {
            let protection = kSecAttrAccessibleWhenUnlockedThisDeviceOnly;
            let preferred =
                SEC_ACCESS_BIOMETRY_CURRENT_SET | SEC_ACCESS_OR | SEC_ACCESS_DEVICE_PASSCODE;
            let mut access = SecAccessControlCreateWithFlags(
                std::ptr::null(),
                protection,
                preferred,
                std::ptr::null_mut(),
            );
            if access.is_null() {
                access = SecAccessControlCreateWithFlags(
                    std::ptr::null(),
                    protection,
                    SEC_ACCESS_USER_PRESENCE,
                    std::ptr::null_mut(),
                );
            }
            CfRef::new(access).context("Touch ID keychain access control is unavailable")
        }
    }

    unsafe fn cf_string(text: &str) -> anyhow::Result<CfRef> {
        let cstring = std::ffi::CString::new(text).context("invalid keychain label")?;
        let ptr = unsafe {
            CFStringCreateWithCString(std::ptr::null(), cstring.as_ptr(), CF_STRING_UTF8)
        };
        CfRef::new(ptr).context("failed to create a keychain string")
    }

    unsafe fn cf_data(bytes: &[u8]) -> anyhow::Result<CfRef> {
        let ptr = unsafe { CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize) };
        CfRef::new(ptr).context("failed to create keychain data")
    }

    unsafe fn cf_dict(pairs: &[(*const c_void, *const c_void)]) -> anyhow::Result<CfRef> {
        let keys: Vec<*const c_void> = pairs.iter().map(|pair| pair.0).collect();
        let values: Vec<*const c_void> = pairs.iter().map(|pair| pair.1).collect();
        let ptr = unsafe {
            CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                pairs.len() as isize,
                std::ptr::addr_of!(kCFTypeDictionaryKeyCallBacks),
                std::ptr::addr_of!(kCFTypeDictionaryValueCallBacks),
            )
        };
        CfRef::new(ptr).context("failed to create a keychain query")
    }

    unsafe fn evaluate_device_owner() -> anyhow::Result<()> {
        unsafe {
            let framework =
                c"/System/Library/Frameworks/LocalAuthentication.framework/LocalAuthentication";
            let _handle = dlopen(framework.as_ptr(), RTLD_LAZY);
            let class = objc_getClass(c"LAContext".as_ptr());
            if class.is_null() {
                bail!("Touch ID is unavailable on this Mac");
            }
            let context = msg_send0(class, selector(c"alloc"));
            let context = msg_send0(context, selector(c"init"));
            if context.is_null() {
                bail!("Touch ID is unavailable on this Mac");
            }
            let allowed = msg_send_bool(
                context,
                selector(c"canEvaluatePolicy:error:"),
                LA_POLICY_DEVICE_OWNER_AUTHENTICATION,
                std::ptr::null_mut(),
            );
            if !allowed {
                let _ = msg_send0(context, selector(c"release"));
                bail!("Touch ID or device authentication is unavailable");
            }
            let reason = ns_string(c"Unlock Spark Authenticator");
            let state = Arc::new(WaitState {
                lock: Mutex::new(None),
                cv: Condvar::new(),
            });
            let owned = OwnedWait(Arc::into_raw(Arc::clone(&state)));
            let mut block = AuthBlock {
                isa: std::ptr::addr_of!(_NSConcreteStackBlock),
                flags: BLOCK_HAS_COPY_DISPOSE,
                reserved: 0,
                invoke: auth_reply,
                descriptor: &BLOCK_DESCRIPTOR,
                state: owned.0,
            };
            msg_send_eval(
                context,
                selector(c"evaluatePolicy:localizedReason:reply:"),
                LA_POLICY_DEVICE_OWNER_AUTHENTICATION,
                reason,
                &mut block,
            );
            let accepted = wait_for_auth(&state, Duration::from_secs(90));
            if accepted.is_none() {
                let _ = msg_send0(context, selector(c"invalidate"));
            }
            let accepted = accepted.or_else(|| wait_for_auth(&state, Duration::from_secs(5)));
            let _ = msg_send0(reason, selector(c"release"));
            let _ = msg_send0(context, selector(c"release"));
            drop(owned);
            if accepted == Some(true) {
                Ok(())
            } else {
                bail!("Touch ID authentication was cancelled or failed");
            }
        }
    }

    fn wait_for_auth(state: &WaitState, timeout: Duration) -> Option<bool> {
        let guard = state.lock.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(value) = *guard {
            return Some(value);
        }
        let (guard, wait) = state
            .cv
            .wait_timeout(guard, timeout)
            .unwrap_or_else(|err| err.into_inner());
        let _ = wait;
        *guard
    }

    unsafe extern "C" fn copy_wait_state(dst: *mut c_void, src: *mut c_void) {
        if dst.is_null() || src.is_null() {
            return;
        }
        unsafe {
            let src = &*src.cast::<AuthBlock>();
            let dst = &mut *dst.cast::<AuthBlock>();
            if !src.state.is_null() {
                Arc::increment_strong_count(src.state);
            }
            dst.state = src.state;
        }
    }

    unsafe extern "C" fn dispose_wait_state(block: *mut c_void) {
        if block.is_null() {
            return;
        }
        unsafe {
            let block = &mut *block.cast::<AuthBlock>();
            if block.state.is_null() {
                return;
            }
            Arc::decrement_strong_count(block.state);
            block.state = std::ptr::null();
        }
    }

    unsafe extern "C" fn auth_reply(block: *mut AuthBlock, success: ObjcBool, _error: *mut c_void) {
        unsafe {
            if block.is_null() || (*block).state.is_null() {
                return;
            }
            let state = &*(*block).state;
            let mut guard = state.lock.lock().unwrap_or_else(|err| err.into_inner());
            *guard = Some(objc_bool(success));
            state.cv.notify_one();
        }
    }

    fn objc_bool(value: ObjcBool) -> bool {
        #[cfg(target_arch = "aarch64")]
        {
            value
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            value != 0
        }
    }

    unsafe fn selector(name: &CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn msg_send0(receiver: *mut c_void, selector: *const c_void) -> *mut c_void {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(receiver, selector)
        }
    }

    unsafe fn msg_send_bool(
        receiver: *mut c_void,
        selector: *const c_void,
        policy: isize,
        error: *mut *mut c_void,
    ) -> bool {
        unsafe {
            type Msg = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                isize,
                *mut *mut c_void,
            ) -> ObjcBool;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            objc_bool(msg(receiver, selector, policy, error))
        }
    }

    unsafe fn msg_send_eval(
        receiver: *mut c_void,
        selector: *const c_void,
        policy: isize,
        reason: *mut c_void,
        block: *mut AuthBlock,
    ) {
        unsafe {
            type Msg = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                isize,
                *mut c_void,
                *mut AuthBlock,
            );
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(receiver, selector, policy, reason, block);
        }
    }

    unsafe fn ns_string(text: &CStr) -> *mut c_void {
        unsafe {
            let class = objc_getClass(c"NSString".as_ptr());
            let allocated = msg_send0(class, selector(c"alloc"));
            type Msg =
                unsafe extern "C" fn(*mut c_void, *const c_void, *const c_char) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(allocated, selector(c"initWithUTF8String:"), text.as_ptr())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn auth_block_copy_retains_wait_state_until_dispose() {
            let state = Arc::new(WaitState {
                lock: Mutex::new(None),
                cv: Condvar::new(),
            });
            let owned = OwnedWait(Arc::into_raw(Arc::clone(&state)));
            assert_eq!(Arc::strong_count(&state), 2);
            let mut stack = AuthBlock {
                isa: std::ptr::addr_of!(_NSConcreteStackBlock),
                flags: BLOCK_HAS_COPY_DISPOSE,
                reserved: 0,
                invoke: auth_reply,
                descriptor: &BLOCK_DESCRIPTOR,
                state: owned.0,
            };
            let copied = unsafe { _Block_copy(std::ptr::addr_of_mut!(stack).cast()) };
            assert!(!copied.is_null());
            assert_eq!(Arc::strong_count(&state), 3);
            unsafe { _Block_release(copied) };
            assert_eq!(Arc::strong_count(&state), 2);
            drop(owned);
            assert_eq!(Arc::strong_count(&state), 1);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod device_auth {
    use anyhow::bail;
    use crown::core::Zeroizing;

    pub fn authorize() -> anyhow::Result<()> {
        bail!("Touch ID is only available on macOS");
    }

    pub fn store_key(_key: &[u8; 32]) -> anyhow::Result<()> {
        authorize()?;
        bail!("Keychain storage is only available on macOS");
    }

    pub fn load_key() -> anyhow::Result<Zeroizing<[u8; 32]>> {
        authorize()?;
        bail!("Keychain storage is only available on macOS");
    }
}

trait ZeroizingStringExt {
    fn zeroize(&mut self);
}

impl ZeroizingStringExt for Zeroizing<Vec<u8>> {
    fn zeroize(&mut self) {
        let taken = std::mem::take(&mut **self);
        drop(Zeroizing::new(taken));
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use spark_core::{ItemAction, QueryContext};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::util::BuiltinPlugin;

    const SENTINEL_SECRET: &str = "spark-totp-sentinel-secret";
    const SENTINEL_B32: &str = "ONYGC4TLFV2G65DQFVZWK3TUNFXGK3BNONSWG4TFOQ";
    const SENTINEL_PASSWORD: &str = "MasterPW-Sentinel-9f3a";
    const GITHUB_URI: &str = "otpauth://totp/GitHub:sentinel@example.com?secret=ONYGC4TLFV2G65DQFVZWK3TUNFXGK3BNONSWG4TFOQ&issuer=GitHub&algorithm=SHA1&digits=6&period=30";

    fn plugin() -> (tempfile::TempDir, TotpVaultPlugin) {
        let dir = tempfile::tempdir().expect("tempdir");
        let plugin = TotpVaultPlugin::new(dir.path().to_path_buf());
        (dir, plugin)
    }

    fn ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
        let raw_query = match trigger {
            Some(trigger) if terms.is_empty() => trigger.to_owned(),
            Some(trigger) => format!("{trigger} {terms}"),
            None => terms.to_owned(),
        };
        QueryContext {
            generation: 1,
            raw_query,
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 50,
        }
    }

    fn visible(item: &SearchItem) -> String {
        format!(
            "{}\n{}\n{}\n{}",
            item.title,
            item.subtitle,
            item.preview_text.as_deref().unwrap_or(""),
            item.badge.as_deref().unwrap_or("")
        )
    }

    #[test]
    fn metadata_matches_contract() {
        assert_eq!(META.id, "totp-vault");
        assert_eq!(META.name, "Authenticator & Secrets");
        assert_eq!(
            META.description,
            "Encrypted TOTP 2FA vault with browser auto-match, strong passwords & SSH keys"
        );
        assert_eq!(META.trigger, "otp");
        assert_eq!(META.icon_key, "key");
        assert_eq!(META.accent_hex, "#10B981");
        assert_eq!(META.category, "Security");
        assert_eq!(
            META.placeholder,
            "Search 2FA codes, otp add <uri>, pw 24, or key ed25519"
        );
        assert_eq!(META.debounce_ms, 20);
        assert_eq!(UNLOCK_TTL, Duration::from_secs(900));
        assert_eq!(ARGON2_MEMORY_KIB, 19_456);
        assert_eq!(ARGON2_TIME, 2);
        assert_eq!(ARGON2_THREADS, 1);
    }

    #[test]
    fn rfc6238_vectors_sha1_sha256_sha512() {
        let sha1 = b"12345678901234567890";
        let sha256 = b"12345678901234567890123456789012";
        let sha512 = b"1234567890123456789012345678901234567890123456789012345678901234";
        let sha1_vectors = [
            (59u64, 94287082u32),
            (1_111_111_109, 7081804),
            (1_111_111_111, 14050471),
            (1_234_567_890, 89005924),
            (2_000_000_000, 69279037),
            (20_000_000_000, 65353130),
        ];
        let sha256_vectors = [
            (59u64, 46119246u32),
            (1_111_111_109, 68084774),
            (1_111_111_111, 67062674),
            (1_234_567_890, 91819424),
            (2_000_000_000, 90698825),
            (20_000_000_000, 77737706),
        ];
        let sha512_vectors = [
            (59u64, 90693936u32),
            (1_111_111_109, 25091201),
            (1_111_111_111, 99943326),
            (1_234_567_890, 93441116),
            (2_000_000_000, 38618901),
            (20_000_000_000, 47863826),
        ];
        for (time, expected) in sha1_vectors {
            assert_eq!(
                compute_totp(sha1, TotpAlgo::Sha1, time, 30, 8).unwrap(),
                expected,
                "sha1 {time}"
            );
        }
        for (time, expected) in sha256_vectors {
            assert_eq!(
                compute_totp(sha256, TotpAlgo::Sha256, time, 30, 8).unwrap(),
                expected,
                "sha256 {time}"
            );
        }
        for (time, expected) in sha512_vectors {
            assert_eq!(
                compute_totp(sha512, TotpAlgo::Sha512, time, 30, 8).unwrap(),
                expected,
                "sha512 {time}"
            );
        }
        assert!(compute_totp(sha1, TotpAlgo::Sha1, 59, 0, 8).is_err());
        assert!(compute_totp(sha1, TotpAlgo::Sha1, 59, 30, 5).is_err());
    }

    #[test]
    fn code_formatting_and_remaining_seconds() {
        assert_eq!(format_code(&raw_digits(123456, 6)), "123 456");
        assert_eq!(format_code(&raw_digits(94287082, 8)), "9428 7082");
        assert_eq!(format_code(&raw_digits(7081804, 8)), "0708 1804");
        assert_eq!(raw_digits(7081804, 8), "07081804");
        assert!(!raw_digits(123456, 6).contains(' '));
        assert_eq!(remaining_seconds(59, 30), 1);
        assert_eq!(remaining_seconds(30, 30), 30);
        assert_eq!(remaining_seconds(0, 30), 30);
        assert_eq!(remaining_seconds(90, 30), 30);
    }

    #[test]
    fn base32_edge_cases() {
        assert_eq!(decode_base32("MY======").unwrap(), b"f");
        assert_eq!(decode_base32("MZXQ====").unwrap(), b"fo");
        assert_eq!(decode_base32("MZXW6===").unwrap(), b"foo");
        assert_eq!(decode_base32("MZXW6YQ=").unwrap(), b"foob");
        assert_eq!(decode_base32("MZXW6YTB").unwrap(), b"fooba");
        assert_eq!(decode_base32("mzxw6ytb").unwrap(), b"fooba");
        assert_eq!(decode_base32("MZ XW-6Y TB").unwrap(), b"fooba");
        assert_eq!(decode_base32("MZXW6YTBOI======").unwrap(), b"foobar");
        assert_eq!(
            decode_base32("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap(),
            b"12345678901234567890"
        );
        assert_eq!(
            decode_base32(SENTINEL_B32).unwrap(),
            SENTINEL_SECRET.as_bytes()
        );
        assert_eq!(canonical_base32(b"fooba"), "MZXW6YTB");
        assert!(decode_base32("").is_err());
        assert!(decode_base32("====").is_err());
        assert!(decode_base32("MZXW6YT!").is_err());
        assert!(decode_base32("MZXW6YTB====AAAA").is_err());
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_decode("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(base64_decode(&base64_encode(b"f")).unwrap(), b"f");
        assert_eq!(base64_decode("Zg==").unwrap(), b"f");
        assert_eq!(base64_decode("Zg").unwrap(), b"f");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
    }

    #[test]
    fn otpauth_uri_parsing() {
        let from_path = parse_otpauth_uri(
            "otpauth://totp/GitHub:alice@example.com?secret=JBSWY3DPEHPK3PXP&digits=6&period=30",
        )
        .unwrap();
        assert_eq!(from_path.issuer, "GitHub");
        assert_eq!(from_path.account, "alice@example.com");
        assert_eq!(from_path.secret_b32, "JBSWY3DPEHPK3PXP");
        assert_eq!(from_path.domains, vec!["github.com".to_owned()]);
        assert_eq!(decode_base32("JBSWY3DP").unwrap(), b"Hello");

        let from_param = parse_otpauth_uri(
            "otpauth://totp/alice%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=GitHub&algorithm=SHA256&digits=8&period=60",
        )
        .unwrap();
        assert_eq!(from_param.issuer, "GitHub");
        assert_eq!(from_param.account, "alice@example.com");
        assert_eq!(from_param.algorithm, TotpAlgo::Sha256);
        assert_eq!(from_param.digits, 8);
        assert_eq!(from_param.period, 60);

        let override_issuer = parse_otpauth_uri(
            "otpauth://totp/PathIssuer:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=QueryIssuer",
        )
        .unwrap();
        assert_eq!(override_issuer.issuer, "QueryIssuer");
        assert_eq!(override_issuer.account, "alice@example.com");

        let spaced = parse_otpauth_uri(
            "otpauth://totp/Example:alice?secret=JBSW Y3DP EHPK 3PXP&algorithm=SHA-512",
        )
        .unwrap();
        assert_eq!(spaced.secret_b32, "JBSWY3DPEHPK3PXP");
        assert_eq!(spaced.algorithm, TotpAlgo::Sha512);
        let hyphenated =
            parse_otpauth_uri("otpauth://totp/Example:alice?secret=jbsw-y3dp-ehpk-3pxp").unwrap();
        assert_eq!(&*hyphenated.secret, &*spaced.secret);

        let cloudflare = parse_otpauth_uri(
            "otpauth://totp/Cloudflare:ops?secret=JBSWY3DPEHPK3PXP&domains=dash.cloudflare.com",
        )
        .unwrap();
        assert_eq!(cloudflare.domains[0], "cloudflare.com");
        assert!(
            cloudflare
                .domains
                .iter()
                .any(|domain| domain == "dash.cloudflare.com")
        );
        let google = parse_otpauth_uri("otpauth://totp/Google:me?secret=JBSWY3DPEHPK3PXP").unwrap();
        assert_eq!(google.domains, vec!["google.com".to_owned()]);
    }

    #[test]
    fn otpauth_rejects_invalid_scheme() {
        assert!(parse_otpauth_uri("https://github.com/settings").is_err());
        assert!(parse_otpauth_uri("otpauth://hotp/GitHub:alice?secret=JBSWY3DPEHPK3PXP").is_err());
        assert!(parse_otpauth_uri("otpauth://totp/GitHub:alice?secret=****").is_err());
        assert!(parse_otpauth_uri("not a uri").is_err());
        assert!(parse_otpauth_uri("otpauth://totp/GitHub:alice?digits=6").is_err());
        let err = parse_otpauth_uri("otpauth://hotp/GitHub:alice?secret=JBSWY3DPEHPK3PXP")
            .unwrap_err()
            .to_string();
        assert!(!err.contains("JBSWY3DPEHPK3PXP"));
    }

    #[test]
    fn vault_round_trip_hides_plaintext_and_locks() {
        let (_dir, vault) = plugin();
        vault.setup(SENTINEL_PASSWORD).unwrap();
        let summary = vault.add_otpauth_uri(GITHUB_URI).unwrap();
        assert_eq!(summary.issuer, "GitHub");
        assert_eq!(summary.account, "sentinel@example.com");
        assert!(summary.domains.contains(&"github.com".to_owned()));
        let path = vault.vault_file_path();
        let bytes = std::fs::read(&path).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(!text.contains(SENTINEL_SECRET));
        assert!(!text.contains(SENTINEL_B32));
        assert!(!text.contains(SENTINEL_PASSWORD));
        assert!(!text.contains("sentinel@example.com"));
        assert!(!text.contains("secret_b32"));
        let envelope: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(envelope["schema_version"], 1);
        assert_eq!(envelope["kdf"], "argon2id");
        for field in ["salt_b64", "nonce_b64", "ciphertext_b64", "tag_b64"] {
            assert!(envelope[field].as_str().unwrap().len() > 8, "{field}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        vault.lock();
        assert!(!vault.is_unlocked());
        assert!(vault.list_accounts().is_err());
        let err = vault.unlock("wrong-password").unwrap_err().to_string();
        assert!(err.contains("Wrong master password"));
        assert!(!err.contains("wrong-password"));
        assert!(!vault.is_unlocked());
        vault.unlock(SENTINEL_PASSWORD).unwrap();
        let accounts = vault.list_accounts().unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].id, summary.id);
        assert_eq!(accounts[0].issuer, "GitHub");
        vault.lock();
        assert!(!vault.is_unlocked());
        assert!(vault.list_accounts().is_err());
    }

    #[test]
    fn pending_uri_saved_on_setup() {
        let (_dir, vault) = plugin();
        let err = vault.add_otpauth_uri(GITHUB_URI).unwrap_err().to_string();
        assert!(err.contains("otp setup"));
        assert!(!err.contains(SENTINEL_B32));
        assert!(!vault.vault_file_path().exists());
        vault.setup(SENTINEL_PASSWORD).unwrap();
        let accounts = vault.list_accounts().unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].account, "sentinel@example.com");
        let stored = std::fs::read_to_string(vault.vault_file_path()).unwrap();
        assert!(!stored.contains(SENTINEL_B32));
    }

    #[tokio::test]
    async fn browser_match_boosts_current_site() {
        let (_dir, vault) = plugin();
        vault.setup(SENTINEL_PASSWORD).unwrap();
        vault.add_otpauth_uri(GITHUB_URI).unwrap();
        vault
            .add_otpauth_uri(
                "otpauth://totp/Google:me@gmail.com?secret=JBSWY3DPEHPK3PXP&issuer=Google",
            )
            .unwrap();
        vault.set_active_browser_url(Some("https://github.com/settings/security".to_owned()));
        assert!(vault.matches_global_query("code"));
        assert!(vault.matches_global_query("码"));
        assert!(vault.matches_global_query("auth"));
        assert!(vault.matches_global_query("github"));
        assert!(vault.matches_global_query("GitHub"));
        assert!(!vault.matches_global_query("weather"));
        let items = vault
            .run_query(&ctx(Some("otp"), ""), &CancellationToken::new())
            .await;
        assert!(items[0].title.contains("GitHub"), "{}", items[0].title);
        assert!(
            items[0].badge.as_deref().unwrap().contains("Current Site"),
            "{:?}",
            items[0].badge
        );
        let google = items
            .iter()
            .find(|item| item.title.contains("Google"))
            .unwrap();
        assert!(items[0].score >= google.score + SITE_MATCH_BOOST);
        vault.lock();
        assert!(!vault.matches_global_query("code"));
    }

    #[test]
    fn password_generator_length_and_classes() {
        assert_eq!(clamp_password_length(4), 8);
        assert_eq!(clamp_password_length(24), 24);
        assert_eq!(clamp_password_length(500), 128);
        let first = generate_password_options(24).unwrap();
        let second = generate_password_options(8).unwrap();
        assert_eq!(first.length, 24);
        assert_eq!(first.strong.len(), 24);
        assert_eq!(first.url_safe.len(), 24);
        assert_eq!(second.strong.len(), 8);
        assert_eq!(generate_password_options(4).unwrap().strong.len(), 8);
        assert_eq!(
            generate_password_options(1_000).unwrap().url_safe.len(),
            128
        );
        assert!(first.strong.bytes().all(|byte| {
            STRONG_UPPER.contains(&byte)
                || STRONG_LOWER.contains(&byte)
                || STRONG_DIGIT.contains(&byte)
                || STRONG_SYMBOL.contains(&byte)
        }));
        assert!(
            first
                .strong
                .bytes()
                .any(|byte| STRONG_UPPER.contains(&byte))
        );
        assert!(
            first
                .strong
                .bytes()
                .any(|byte| STRONG_LOWER.contains(&byte))
        );
        assert!(
            first
                .strong
                .bytes()
                .any(|byte| STRONG_DIGIT.contains(&byte))
        );
        assert!(
            first
                .strong
                .bytes()
                .any(|byte| STRONG_SYMBOL.contains(&byte))
        );
        assert!(
            first
                .url_safe
                .bytes()
                .all(|byte| URL_SAFE_ALPHABET.contains(&byte))
        );
        assert!(
            first
                .url_safe
                .bytes()
                .any(|byte| STRONG_DIGIT.contains(&byte))
        );
        assert_ne!(first.strong, second.strong);
        let parts: Vec<&str> = first.passphrase.split('-').collect();
        assert_eq!(parts.len(), 5);
        for word in &parts[..4] {
            assert!(DICEWARE_WORDS.contains(word), "{word}");
        }
        assert_eq!(parts[4].len(), 2);
        assert!(parts[4].chars().all(|character| character.is_ascii_digit()));
        assert_ne!(
            first.passphrase,
            generate_password_options(24).unwrap().passphrase
        );
    }

    #[tokio::test]
    async fn password_query_copies_clean_value() {
        let (_dir, vault) = plugin();
        let items = vault
            .run_query(&ctx(None, "pw 8"), &CancellationToken::new())
            .await;
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title.chars().count(), 8);
        assert_eq!(items[1].title.chars().count(), 8);
        match &items[0].primary_action {
            ItemAction::CopyText { text } => assert_eq!(text, &items[0].title),
            other => panic!("expected CopyText, got {other:?}"),
        }
        assert!(items[2].title.contains('-'));
        assert!(vault.matches_global_query("password gen 16"));
        assert!(!vault.matches_global_query("password"));
    }

    #[test]
    fn ed25519_openssh_public_key_and_signature() {
        let material = generate_ed25519("spark").unwrap();
        assert!(material.public_line.starts_with("ssh-ed25519 AAAA"));
        assert!(material.public_line.ends_with(" spark"));
        assert!(material.fingerprint.starts_with("SHA256:"));
        assert!(!material.fingerprint.contains('='));
        let mut parts = material.public_line.split_whitespace();
        assert_eq!(parts.next(), Some("ssh-ed25519"));
        let encoded = parts.next().unwrap();
        assert!(encoded.starts_with("AAAA"));
        assert_eq!(parts.next(), Some("spark"));
        let blob = base64_decode(encoded).unwrap();
        assert_eq!(&blob[..4], &[0, 0, 0, 11]);
        assert_eq!(&blob[4..15], b"ssh-ed25519");
        assert_eq!(blob.len(), 4 + 11 + 4 + 32);
        let private_key =
            crown::ed25519::Ed25519PrivateKey::from_slice(material.seed.as_slice()).unwrap();
        let signature = private_key.sign(b"totp-vault");
        private_key
            .public_key()
            .verify(b"totp-vault", &signature)
            .unwrap();
        assert_eq!(
            openssh_public_line(private_key.public_key().as_bytes(), "spark"),
            material.public_line
        );
        assert!(
            material
                .private_openssh
                .as_str()
                .contains("-----BEGIN OPENSSH PRIVATE KEY-----")
        );
        assert!(
            material
                .private_openssh
                .as_str()
                .contains("-----END OPENSSH PRIVATE KEY-----")
        );
        let body: String = material
            .private_openssh
            .as_str()
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let raw = base64_decode(&body).unwrap();
        assert!(raw.starts_with(b"openssh-key-v1\0"));
        let commented = generate_ed25519("laptop").unwrap();
        assert!(commented.public_line.ends_with(" laptop"));
    }

    #[test]
    fn ssh_keypair_save_is_private_and_non_clobber() {
        let dir = tempfile::tempdir().unwrap();
        let material = generate_ed25519("spark").unwrap();
        let (private_path, public_path) = save_ssh_keypair(dir.path(), &material).unwrap();
        assert_eq!(private_path.file_name().unwrap(), "id_ed25519");
        assert_eq!(public_path.file_name().unwrap(), "id_ed25519.pub");
        let public_text = std::fs::read_to_string(&public_path).unwrap();
        assert_eq!(public_text.trim_end(), material.public_line);
        assert!(
            std::fs::read_to_string(&private_path)
                .unwrap()
                .contains("-----BEGIN OPENSSH PRIVATE KEY-----")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&private_path)
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert_eq!(
                std::fs::metadata(&public_path)
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o644
            );
        }
        let original = std::fs::read(&private_path).unwrap();
        let again = generate_ed25519("other").unwrap();
        let (second_private, _) = save_ssh_keypair(dir.path(), &again).unwrap();
        assert_ne!(second_private, private_path);
        assert_eq!(std::fs::read(&private_path).unwrap(), original);
        assert!(second_private.is_file());
        assert_ne!(std::fs::read(&second_private).unwrap(), original);
    }

    #[test]
    fn global_queries_cover_the_contract() {
        let (_dir, vault) = plugin();
        for query in [
            "otp",
            "OTP",
            "totp",
            "2fa",
            "验证码",
            "动态码",
            "authenticator",
            "pw",
            "pw 24",
            "password gen",
            "随机密码",
            "生成密码 20",
            "ssh key",
            "keygen",
            "ed25519",
            "key ed25519 work",
            "otp add otpauth://totp/Example:a?secret=JBSWY3DPEHPK3PXP",
        ] {
            assert!(vault.matches_global_query(query), "{query}");
        }
        assert!(!vault.matches_global_query(""));
        assert!(!vault.matches_global_query("hello world"));
        assert!(!vault.matches_global_query("keyboard"));
        assert!(!vault.matches_global_query("code"));
    }

    #[tokio::test]
    async fn unlock_ui_never_shows_the_master_password() {
        let (_dir, vault) = plugin();
        vault.setup(SENTINEL_PASSWORD).unwrap();
        vault.lock();
        let password = SENTINEL_PASSWORD;
        let items = vault
            .run_query(
                &ctx(Some("otp"), &format!("unlock {password}")),
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(items.len(), 1);
        assert!(!visible(&items[0]).contains(password));
        let ItemAction::ExecutePlugin {
            plugin_id,
            action_id,
            payload,
        } = &items[0].primary_action
        else {
            panic!("expected staged unlock action");
        };
        assert_eq!(plugin_id, "totp-vault");
        assert_eq!(action_id, "unlock");
        assert!(!payload.contains(password));
        let outcome = vault
            .run_execute(action_id, payload, &CancellationToken::new())
            .await
            .unwrap();
        let toast = outcome.toast.unwrap_or_default();
        assert!(!toast.contains(password));
        assert!(outcome.copy_text.is_none());
        assert!(vault.is_unlocked());
    }

    #[test]
    fn unlock_ttl_expires_at_15_minutes() {
        let start = Instant::now();
        assert!(!inactivity_expired(
            start,
            start + Duration::from_secs(899),
            UNLOCK_TTL
        ));
        assert!(inactivity_expired(start, start + UNLOCK_TTL, UNLOCK_TTL));
        assert!(session_is_stale(None, start));
    }

    #[tokio::test]
    async fn copy_executes_raw_digits_without_spaces() {
        let (_dir, vault) = plugin();
        assert_eq!(BuiltinPlugin::meta(&vault).id, "totp-vault");
        vault.setup(SENTINEL_PASSWORD).unwrap();
        let summary = vault.add_otpauth_uri(GITHUB_URI).unwrap();
        let before = now_secs();
        let outcome =
            BuiltinPlugin::execute(&vault, "copy-code", &summary.id, &CancellationToken::new())
                .await
                .unwrap();
        let after = now_secs();
        assert!(outcome.close_launcher);
        let copied = outcome.copy_text.unwrap();
        assert_eq!(copied.len(), 6);
        assert!(copied.chars().all(|character| character.is_ascii_digit()));
        assert!(!copied.contains(' '));
        assert!(!outcome.toast.unwrap_or_default().contains(&copied));
        let secret = decode_base32(SENTINEL_B32).unwrap();
        let mut expected = Vec::new();
        let mut stamp = before;
        loop {
            expected.push(raw_digits(
                compute_totp(&secret, TotpAlgo::Sha1, stamp, 30, 6).unwrap(),
                6,
            ));
            if stamp >= after {
                break;
            }
            stamp = stamp.saturating_add(1);
        }
        assert!(
            expected.iter().any(|code| code == &copied),
            "copied {copied} not in {expected:?} for {before}..={after}"
        );
    }

    #[test]
    fn resolve_staged_rejects_payloads_that_were_not_staged() {
        let (_dir, vault) = plugin();
        let err = vault
            .resolve_staged(StagedKind::Unlock, SENTINEL_PASSWORD)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "That action expired. Enter it again.");
        let err = vault
            .resolve_staged(StagedKind::AddUri, GITHUB_URI)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "That action expired. Enter it again.");
        assert!(!err.contains(SENTINEL_B32));
    }

    fn flip_envelope_field(path: &std::path::Path, field: &str) {
        let bytes = std::fs::read(path).unwrap();
        let mut envelope: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let text = envelope[field].as_str().unwrap().to_owned();
        let mut raw = base64_decode(&text).unwrap();
        assert!(!raw.is_empty(), "{field}");
        raw[0] ^= 0x01;
        envelope[field] = serde_json::Value::String(base64_encode(&raw));
        std::fs::write(path, serde_json::to_vec_pretty(&envelope).unwrap()).unwrap();
    }

    #[test]
    fn tampered_aead_fields_and_truncated_json_do_not_unlock() {
        for field in ["ciphertext_b64", "tag_b64", "nonce_b64"] {
            let (_dir, vault) = plugin();
            vault.setup(SENTINEL_PASSWORD).unwrap();
            vault.lock();
            flip_envelope_field(&vault.vault_file_path(), field);
            let err = vault.unlock(SENTINEL_PASSWORD).unwrap_err().to_string();
            assert!(
                err.contains("Wrong master password") || err.contains("damaged"),
                "{field}: {err}"
            );
            assert!(!err.contains(SENTINEL_PASSWORD));
            assert!(!vault.is_unlocked());
        }
        let (_dir, vault) = plugin();
        vault.setup(SENTINEL_PASSWORD).unwrap();
        vault.lock();
        std::fs::write(vault.vault_file_path(), b"{\"schema_version\":1").unwrap();
        let err = vault.unlock(SENTINEL_PASSWORD).unwrap_err().to_string();
        assert!(err.contains("damaged"), "{err}");
        assert!(!vault.is_unlocked());
    }

    #[tokio::test]
    async fn wrong_password_execute_does_not_unlock() {
        let (_dir, vault) = plugin();
        vault.setup(SENTINEL_PASSWORD).unwrap();
        vault.lock();
        let wrong = "not-the-master-password";
        let items = vault
            .run_query(
                &ctx(Some("otp"), &format!("unlock {wrong}")),
                &CancellationToken::new(),
            )
            .await;
        let ItemAction::ExecutePlugin {
            action_id, payload, ..
        } = &items[0].primary_action
        else {
            panic!("expected staged unlock");
        };
        assert_eq!(action_id, "unlock");
        assert!(!payload.contains(wrong));
        let err = BuiltinPlugin::execute(&vault, action_id, payload, &CancellationToken::new())
            .await
            .unwrap_err();
        let message = err.to_string();
        assert!(message.contains("Wrong master password"), "{message}");
        assert!(!message.contains(wrong));
        assert!(!vault.is_unlocked());
    }
}
