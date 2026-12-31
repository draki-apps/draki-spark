//! Bitwarden CLI search. Passwords are fetched only when a copy action runs.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "bitwarden",
    name: "Bitwarden",
    description: "Search a Bitwarden vault and copy logins on demand",
    trigger: "bw",
    icon_key: "key",
    accent_hex: "#175DDC",
    category: "Security",
    placeholder: "Search vault",
    debounce_ms: 120,
};

const VAULT_KEYWORDS: &[&str] = &[
    "bitwarden",
    "vault",
    "bw",
    "密码库",
    "密码管理",
    "密码管理器",
];
const LOGIN_INTENTS: &[&str] = &[
    "password", "login", "pass", "密码", "账号", "登录", "totp", "2fa",
];
const EXACT_HOST_BOOST: i64 = 3_500;
const DOMAIN_BOOST: i64 = 3_000;

const NOT_INSTALLED: &str = "Bitwarden CLI not found — brew install bitwarden-cli";
const LOCKED: &str = "Bitwarden vault locked — run bw unlock and set BW_SESSION";
const UNAUTHENTICATED: &str = "Bitwarden not logged in — run bw login";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VaultLogin {
    pub id: String,
    pub name: String,
    pub username: String,
    pub uris: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VaultStatus {
    Unlocked,
    Locked,
    Unauthenticated,
    Unknown,
}

#[derive(Clone)]
pub(crate) struct BitwardenPlugin {
    cache: Arc<util::Cache<Vec<VaultLogin>>>,
    active_tab_url: Arc<Mutex<Option<String>>>,
}

impl BitwardenPlugin {
    pub(crate) fn new() -> Self {
        Self {
            cache: Arc::new(util::Cache::new(Duration::from_secs(180))),
            active_tab_url: Arc::new(Mutex::new(None)),
        }
    }

    /// Remember the frontmost browser tab. `None` or a blank string clears it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn set_active_browser_url(&self, url: Option<String>) {
        let normalized = url.and_then(|url| {
            let trimmed = url.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        });
        *util::lock(&self.active_tab_url) = normalized;
    }

    /// Explicit vault keywords always match. Login intents and the active site
    /// name match only while a valid `http`/`https` tab URL is stored.
    pub(crate) fn matches_global_query(&self, query: &str) -> bool {
        if is_exact_keyword(query, VAULT_KEYWORDS) {
            return true;
        }
        let Some(active) = self.active_browser_url() else {
            return false;
        };
        let Some(parsed) = parse_active_http_url(&active) else {
            return false;
        };
        if is_exact_keyword(query, LOGIN_INTENTS) {
            return true;
        }
        query_matches_host(&normalized_query(query), &parsed)
    }

    fn active_browser_url(&self) -> Option<String> {
        util::lock(&self.active_tab_url).clone()
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        if util::normalized_trigger(ctx).is_none()
            && !self.matches_global_query(util::search_text(ctx))
        {
            return Vec::new();
        }
        let Some(binary) = find_bw() else {
            return vec![guide_item(
                NOT_INSTALLED,
                "Install the official Bitwarden CLI, then run bw login",
            )];
        };
        let status = match bw_status(&binary, cancel).await {
            Some(status) => status,
            None => return Vec::new(),
        };
        match status {
            VaultStatus::Locked => {
                vec![guide_item(
                    LOCKED,
                    "Export BW_SESSION from `bw unlock` before searching",
                )]
            }
            VaultStatus::Unauthenticated => {
                vec![guide_item(UNAUTHENTICATED, "Log in with the Bitwarden CLI")]
            }
            VaultStatus::Unknown => {
                vec![guide_item(
                    "Bitwarden status is unavailable",
                    "Check `bw status` and try again",
                )]
            }
            VaultStatus::Unlocked => {
                let logins = self.logins(&binary, cancel).await;
                let active = self.active_browser_url();
                let query = vault_query_text(ctx, active.as_deref());
                if active.is_some() {
                    items_from_logins_for_url(&logins, &query, active.as_deref())
                } else {
                    items_from_logins(&logins, &query)
                }
            }
        }
    }

    async fn logins(&self, binary: &PathBuf, cancel: &CancellationToken) -> Vec<VaultLogin> {
        if let Some(cached) = self.cache.get() {
            return cached;
        }
        let output = util::run_command(&ShellCommand::new(binary, ["list", "items"]), cancel).await;
        let Ok(output) = output else {
            return Vec::new();
        };
        if cancel.is_cancelled() || !output.ok {
            return Vec::new();
        }
        let logins = parse_bw_items(&output.stdout);
        self.cache.set(logins.clone());
        logins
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
        if !valid_item_id(payload) {
            anyhow::bail!("invalid Bitwarden item id");
        }
        let Some(binary) = find_bw() else {
            anyhow::bail!("Bitwarden CLI not found");
        };
        let known = self.cache.get().and_then(|logins| {
            logins
                .into_iter()
                .find(|login| login.id == payload)
                .map(|login| login.name)
        });
        match action_id {
            "copy_password" => {
                copy_secret(&binary, "password", payload, "password", known, cancel).await
            }
            "copy_username" => {
                copy_secret(
                    &binary,
                    "username",
                    payload,
                    "username",
                    known.clone(),
                    cancel,
                )
                .await
            }
            "copy_totp" => copy_secret(&binary, "totp", payload, "TOTP", known, cancel).await,
            other => anyhow::bail!("unsupported bitwarden action `{other}`"),
        }
    }
}

impl BuiltinPlugin for BitwardenPlugin {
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

fn find_bw() -> Option<PathBuf> {
    let home = dirs::home_dir();
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let app_data = std::env::var_os("APPDATA").map(PathBuf::from);
    let (extra_dirs, absolute) = bw_search_locations_from(
        home.as_deref(),
        local_app_data.as_deref(),
        app_data.as_deref(),
    );
    util::find_executable(&["bw", "bw.exe"], &extra_dirs, &absolute)
}

fn bw_search_locations_from(
    home: Option<&Path>,
    local_app_data: Option<&Path>,
    app_data: Option<&Path>,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut extra_dirs = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    let mut absolute = vec![
        PathBuf::from("/opt/homebrew/bin/bw"),
        PathBuf::from("/usr/local/bin/bw"),
    ];
    if let Some(home) = home {
        let local_bin = home.join(".local").join("bin");
        absolute.push(local_bin.join("bw"));
        absolute.push(local_bin.join("bw.exe"));
        extra_dirs.push(local_bin);
    }
    if let Some(local_app_data) = local_app_data {
        extra_dirs.push(local_app_data.to_path_buf());
        absolute.push(local_app_data.join("bw.exe"));
        absolute.push(local_app_data.join("bw"));
    }
    if let Some(app_data) = app_data {
        let npm = app_data.join("npm");
        extra_dirs.push(npm.clone());
        absolute.push(npm.join("bw.exe"));
        absolute.push(npm.join("bw"));
    }
    (extra_dirs, absolute)
}

async fn bw_status(binary: &PathBuf, cancel: &CancellationToken) -> Option<VaultStatus> {
    let output = util::run_command(&ShellCommand::new(binary, ["status"]), cancel)
        .await
        .ok()?;
    if cancel.is_cancelled() {
        return None;
    }
    if !output.ok {
        return Some(VaultStatus::Unknown);
    }
    parse_bw_status(&output.stdout)
}

pub(crate) fn parse_bw_status(text: &str) -> Option<VaultStatus> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    match value.get("status").and_then(|status| status.as_str())? {
        "unlocked" => Some(VaultStatus::Unlocked),
        "locked" => Some(VaultStatus::Locked),
        "unauthenticated" => Some(VaultStatus::Unauthenticated),
        _ => Some(VaultStatus::Unknown),
    }
}

pub(crate) fn parse_bw_items(text: &str) -> Vec<VaultLogin> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items.iter().filter_map(parse_login).collect()
}

fn parse_login(value: &serde_json::Value) -> Option<VaultLogin> {
    if value.get("type").and_then(|kind| kind.as_i64()) != Some(1) {
        return None;
    }
    let id = value
        .get("id")
        .and_then(|id| id.as_str())
        .unwrap_or("")
        .trim();
    if !valid_item_id(id) {
        return None;
    }
    let name = value
        .get("name")
        .and_then(|name| name.as_str())
        .unwrap_or("")
        .trim();
    let login = value.get("login");
    let username = login
        .and_then(|login| login.get("username"))
        .and_then(|username| username.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    let mut uris = Vec::new();
    if let Some(entries) = login
        .and_then(|login| login.get("uris"))
        .and_then(|uris| uris.as_array())
    {
        for entry in entries {
            if let Some(uri) = entry.get("uri").and_then(|uri| uri.as_str())
                && !uri.is_empty()
            {
                uris.push(uri.to_owned());
            }
        }
    }
    let display = if name.is_empty() {
        "Login".to_owned()
    } else {
        name.to_owned()
    };
    Some(VaultLogin {
        id: id.to_owned(),
        name: display,
        username,
        uris,
    })
}

pub(crate) fn items_from_logins(logins: &[VaultLogin], query: &str) -> Vec<SearchItem> {
    items_from_logins_for_url(logins, query, None)
}

pub(crate) fn items_from_logins_for_url(
    logins: &[VaultLogin],
    query: &str,
    active_url: Option<&str>,
) -> Vec<SearchItem> {
    let active = active_url.and_then(parse_active_http_url);
    let login_intent = is_exact_keyword(query, LOGIN_INTENTS);
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for login in logins {
        let uri_blob = login.uris.join(" ");
        let textual = scorer.score(&[
            login.name.as_str(),
            login.username.as_str(),
            uri_blob.as_str(),
        ]);
        let site_match = active
            .as_ref()
            .and_then(|active| best_uri_match(&login.uris, active));
        let Some(score) = boosted_score(textual, site_match, login_intent) else {
            continue;
        };
        let current_site = site_match.is_some();
        let subtitle = if login.username.is_empty() {
            login.uris.first().cloned().unwrap_or_default()
        } else if let Some(uri) = login.uris.first() {
            format!("{} · {}", login.username, uri)
        } else {
            login.username.clone()
        };
        let mut secondary = vec![
            util::named(
                "copy-username",
                "Copy Username",
                "⌘U",
                ItemAction::ExecutePlugin {
                    plugin_id: "bitwarden".to_owned(),
                    action_id: "copy_username".to_owned(),
                    payload: login.id.clone(),
                },
            ),
            util::named(
                "copy-totp",
                "Copy TOTP",
                "⌘T",
                ItemAction::ExecutePlugin {
                    plugin_id: "bitwarden".to_owned(),
                    action_id: "copy_totp".to_owned(),
                    payload: login.id.clone(),
                },
            ),
        ];
        if let Some(uri) = login.uris.first() {
            secondary.push(util::named(
                "open-url",
                "Open Login URL",
                "⌘O",
                ItemAction::OpenUrl { url: uri.clone() },
            ));
        }
        items.push(util::draft_item(ItemDraft {
            id: format!("bitwarden:{}", login.id),
            title: login.name.clone(),
            subtitle,
            kind: ItemKind::Plugin,
            icon_key: "key".to_owned(),
            path: None,
            preview_text: None,
            badge: Some(if current_site {
                "Current Site".to_owned()
            } else {
                "Bitwarden".to_owned()
            }),
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: "bitwarden".to_owned(),
                action_id: "copy_password".to_owned(),
                payload: login.id.clone(),
            },
            secondary,
        }));
    }
    util::sort_items(&mut items);
    items
}

fn guide_item(title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: format!("bitwarden:guide:{title}"),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "key".to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Bitwarden".to_owned()),
        score: 1_000,
        primary: ItemAction::CopyText {
            text: title.to_owned(),
        },
        secondary: Vec::new(),
    })
}

async fn copy_secret(
    binary: &PathBuf,
    field: &str,
    id: &str,
    label: &str,
    known: Option<String>,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let output = util::run_command(&ShellCommand::new(binary, ["get", field, id]), cancel).await?;
    if !output.ok {
        anyhow::bail!("bw get {field} failed");
    }
    let secret = output.stdout.trim().to_owned();
    if secret.is_empty() {
        anyhow::bail!("bw get {field} returned an empty value");
    }
    let name = item_name(binary, id, known, cancel).await;
    Ok(password_outcome(&name, &secret, label))
}

pub(crate) fn password_outcome(item_name: &str, secret: &str, label: &str) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: true,
        toast: Some(format!("Copied {item_name} {label}")),
        copy_text: Some(secret.to_owned()),
        ..PluginActionOutcome::default()
    }
}

async fn item_name(
    binary: &PathBuf,
    id: &str,
    known: Option<String>,
    cancel: &CancellationToken,
) -> String {
    if let Some(name) = known {
        return name;
    }
    let output = util::run_command(&ShellCommand::new(binary, ["get", "item", id]), cancel).await;
    let Ok(output) = output else {
        return "item".to_owned();
    };
    if !output.ok {
        return "item".to_owned();
    }
    name_from_item_json(&output.stdout).unwrap_or_else(|| "item".to_owned())
}

pub(crate) fn name_from_item_json(text: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let name = value
        .get("name")
        .and_then(|name| name.as_str())
        .unwrap_or("")
        .trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}

fn valid_item_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id.len() <= 128
        && id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

fn vault_query_text(ctx: &QueryContext, active_url: Option<&str>) -> String {
    let text = util::search_text(ctx).trim();
    if util::normalized_trigger(ctx).is_some() {
        return text.to_owned();
    }
    if is_exact_keyword(text, VAULT_KEYWORDS) {
        return String::new();
    }
    if active_url.and_then(parse_active_http_url).is_some() && is_exact_keyword(text, LOGIN_INTENTS)
    {
        return String::new();
    }
    text.to_owned()
}

fn normalized_query(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn is_exact_keyword(query: &str, keywords: &[&str]) -> bool {
    let normalized = normalized_query(query);
    !normalized.is_empty() && keywords.iter().any(|keyword| *keyword == normalized)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HostMatch {
    Exact,
    Domain,
}

struct ParsedHost {
    host: String,
    registrable: Option<String>,
}

fn boosted_score(
    textual: Option<i64>,
    site_match: Option<HostMatch>,
    login_intent: bool,
) -> Option<i64> {
    let boost = match site_match {
        Some(HostMatch::Exact) => EXACT_HOST_BOOST,
        Some(HostMatch::Domain) => DOMAIN_BOOST,
        None => 0,
    };
    match textual {
        Some(score) => Some(score.saturating_add(boost)),
        None if boost > 0 && login_intent => Some(boost),
        None => None,
    }
}

fn best_uri_match(uris: &[String], active: &ParsedHost) -> Option<HostMatch> {
    let mut best = None;
    for uri in uris {
        let Some(candidate) = parse_vault_uri(uri) else {
            continue;
        };
        match host_match(active, &candidate) {
            Some(HostMatch::Exact) => return Some(HostMatch::Exact),
            Some(HostMatch::Domain) => best = Some(HostMatch::Domain),
            None => {}
        }
    }
    best
}

fn host_match(active: &ParsedHost, candidate: &ParsedHost) -> Option<HostMatch> {
    if active.host == candidate.host {
        return Some(HostMatch::Exact);
    }
    match (&active.registrable, &candidate.registrable) {
        (Some(left), Some(right)) if left == right => Some(HostMatch::Domain),
        _ => None,
    }
}

fn query_matches_host(needle: &str, parsed: &ParsedHost) -> bool {
    if needle.is_empty() {
        return false;
    }
    if needle == parsed.host {
        return true;
    }
    let bare = parsed
        .host
        .strip_prefix("www.")
        .unwrap_or(parsed.host.as_str());
    if needle == bare {
        return true;
    }
    let Some(registrable) = parsed.registrable.as_deref() else {
        return false;
    };
    if needle == registrable {
        return true;
    }
    registrable
        .split('.')
        .next()
        .is_some_and(|name| name.len() >= 2 && needle == name)
}

fn parse_active_http_url(raw: &str) -> Option<ParsedHost> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    parsed_host_from_url(&url)
}

fn parse_vault_uri(raw: &str) -> Option<ParsedHost> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(url) = url::Url::parse(trimmed) {
        if matches!(url.scheme(), "http" | "https") {
            return parsed_host_from_url(&url);
        }
        return None;
    }
    let prefixed = match trimmed.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => format!("https://{trimmed}"),
    };
    parsed_host_from_url(&url::Url::parse(&prefixed).ok()?)
}

fn parsed_host_from_url(url: &url::Url) -> Option<ParsedHost> {
    let host = url.host_str()?;
    let host = host.trim_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.split('.').any(|label| label.is_empty()) {
        return None;
    }
    Some(ParsedHost {
        registrable: registrable_domain(&host),
        host,
    })
}

fn registrable_domain(host: &str) -> Option<String> {
    if host == "localhost" || host.ends_with(".localhost") || host.parse::<IpAddr>().is_ok() {
        return None;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    let suffix = format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1]);
    if is_multi_part_suffix(&suffix) {
        if labels.len() < 3 {
            return None;
        }
        return Some(labels[labels.len() - 3..].join("."));
    }
    Some(labels[labels.len() - 2..].join("."))
}

fn is_multi_part_suffix(suffix: &str) -> bool {
    MULTI_PART_SUFFIXES.binary_search(&suffix).is_ok()
}

const MULTI_PART_SUFFIXES: &[&str] = &[
    "ac.cn",
    "ac.jp",
    "ac.uk",
    "co.id",
    "co.il",
    "co.in",
    "co.jp",
    "co.kr",
    "co.nz",
    "co.th",
    "co.uk",
    "co.za",
    "com.ar",
    "com.au",
    "com.br",
    "com.cn",
    "com.hk",
    "com.mx",
    "com.my",
    "com.ph",
    "com.sg",
    "com.tr",
    "com.tw",
    "com.ua",
    "com.vn",
    "edu.au",
    "edu.br",
    "edu.cn",
    "github.io",
    "go.jp",
    "gov.au",
    "gov.cn",
    "gov.uk",
    "ltd.uk",
    "me.uk",
    "ne.jp",
    "net.au",
    "net.br",
    "net.cn",
    "net.uk",
    "nhs.uk",
    "or.jp",
    "org.au",
    "org.br",
    "org.cn",
    "org.uk",
    "plc.uk",
    "sch.uk",
];

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS_UNLOCKED: &str = r#"{"status":"unlocked","userEmail":"ada@example.com"}"#;
    const ITEMS: &str = r#"[
        {
            "id": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "name": "GitHub",
            "type": 1,
            "login": {
                "username": "octo",
                "password": "super-secret-password",
                "uris": [{"uri": "https://github.com"}]
            }
        },
        {"id": "note-1", "name": "Note", "type": 2, "notes": "hello"}
    ]"#;

    #[test]
    fn parses_status_and_strips_passwords_from_logins() {
        assert_eq!(
            parse_bw_status(STATUS_UNLOCKED),
            Some(VaultStatus::Unlocked)
        );
        assert_eq!(
            parse_bw_status(r#"{"status":"locked"}"#),
            Some(VaultStatus::Locked)
        );
        let logins = parse_bw_items(ITEMS);
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].name, "GitHub");
        assert_eq!(logins[0].username, "octo");
        assert_eq!(logins[0].uris, vec!["https://github.com".to_owned()]);
        let debug = format!("{logins:?}");
        assert!(!debug.contains("super-secret-password"));
        let items = items_from_logins(&logins, "github");
        assert_eq!(items.len(), 1);
        assert!(items[0].preview_text.is_none());
        assert!(!items[0].subtitle.contains("super-secret-password"));
        assert!(!format!("{:?}", items[0].primary_action).contains("super-secret-password"));
        let outcome = password_outcome("GitHub", "super-secret-password", "password");
        assert_eq!(outcome.toast.as_deref(), Some("Copied GitHub password"));
        assert!(!outcome.toast.unwrap().contains("super-secret-password"));
        assert_eq!(outcome.copy_text.as_deref(), Some("super-secret-password"));
    }

    #[test]
    fn valid_item_id_rejects_cli_flags_and_invalid_chars() {
        assert!(valid_item_id("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"));
        for bad in ["", "--raw", "-v", "abc def", "../etc/passwd"] {
            assert!(!valid_item_id(bad), "expected rejection for {bad:?}");
        }
        assert_eq!(
            name_from_item_json(r#"{"name":"  Vault Item  "}"#).as_deref(),
            Some("Vault Item")
        );
        assert_eq!(name_from_item_json(r#"{"name":"   "}"#), None);
    }

    fn sample(id: &str, name: &str, username: &str, uris: &[&str]) -> VaultLogin {
        VaultLogin {
            id: id.to_owned(),
            name: name.to_owned(),
            username: username.to_owned(),
            uris: uris.iter().map(|uri| (*uri).to_owned()).collect(),
        }
    }

    #[test]
    fn multi_part_suffixes_are_sorted_and_registrable_domains_are_exact() {
        assert!(MULTI_PART_SUFFIXES.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(
            registrable_domain("app.github.com").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            registrable_domain("github.com").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            registrable_domain("shop.example.com.cn").as_deref(),
            Some("example.com.cn")
        );
        assert_eq!(
            registrable_domain("other.com.cn").as_deref(),
            Some("other.com.cn")
        );
        assert_eq!(
            registrable_domain("news.bbc.co.uk").as_deref(),
            Some("bbc.co.uk")
        );
        assert_eq!(
            registrable_domain("bbc.co.uk").as_deref(),
            Some("bbc.co.uk")
        );
        assert_eq!(registrable_domain("localhost"), None);
        assert_eq!(registrable_domain("api.localhost"), None);
        assert_eq!(registrable_domain("127.0.0.1"), None);
        assert_eq!(registrable_domain("::1"), None);
        assert_eq!(registrable_domain("co.uk"), None);
        assert_eq!(registrable_domain("com.cn"), None);
        assert_eq!(
            registrable_domain("foo.github.io").as_deref(),
            Some("foo.github.io")
        );
    }

    #[test]
    fn active_url_boosts_exact_host_and_registrable_domain() {
        let logins = vec![
            sample(
                "gh-app",
                "GitHub App",
                "octo",
                &["https://app.github.com/settings"],
            ),
            sample("gh", "GitHub", "octo", &["https://github.com/login"]),
            sample("slack", "Slack", "octo", &["https://slack.com"]),
        ];
        let items = items_from_logins_for_url(&logins, "", Some("https://app.github.com/repo"));
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "GitHub App");
        assert_eq!(items[0].badge.as_deref(), Some("Current Site"));
        assert_eq!(items[0].score, 3_501);
        assert_eq!(items[1].title, "GitHub");
        assert_eq!(items[1].badge.as_deref(), Some("Current Site"));
        assert_eq!(items[1].score, 3_001);
        assert!(items[0].score > items[1].score);
        assert_eq!(items[2].title, "Slack");
        assert_eq!(items[2].badge.as_deref(), Some("Bitwarden"));
        assert!(items[1].score > items[2].score);

        let from_apex = items_from_logins_for_url(&logins, "", Some("https://github.com/login"));
        let app = from_apex
            .iter()
            .find(|item| item.title == "GitHub App")
            .unwrap();
        let apex = from_apex
            .iter()
            .find(|item| item.title == "GitHub")
            .unwrap();
        assert_eq!(apex.badge.as_deref(), Some("Current Site"));
        assert_eq!(apex.score, 3_501);
        assert_eq!(app.badge.as_deref(), Some("Current Site"));
        assert_eq!(app.score, 3_001);
        assert!(apex.score > app.score);

        let www = items_from_logins_for_url(&logins, "", Some("https://www.github.com/"));
        let apex = www.iter().find(|item| item.title == "GitHub").unwrap();
        assert_eq!(apex.badge.as_deref(), Some("Current Site"));
        assert_eq!(apex.score, 3_001);
    }

    #[test]
    fn multi_level_tlds_do_not_collapse_unrelated_sites() {
        let logins = vec![
            sample("ex", "Example CN", "a", &["https://example.com.cn/login"]),
            sample("other-cn", "Other CN", "b", &["https://other.com.cn"]),
            sample(
                "shop",
                "Shop CN",
                "c",
                &["https://shop.example.com.cn/item"],
            ),
            sample("bbc", "BBC", "d", &["https://bbc.co.uk/iplayer"]),
            sample("news", "BBC News", "e", &["https://news.bbc.co.uk/story"]),
            sample("other-uk", "Other UK", "f", &["https://other.co.uk"]),
            sample("plain", "Example COM", "g", &["https://example.com"]),
        ];
        let cn = items_from_logins_for_url(&logins, "", Some("https://shop.example.com.cn/cart"));
        let example = cn.iter().find(|item| item.title == "Example CN").unwrap();
        let shop = cn.iter().find(|item| item.title == "Shop CN").unwrap();
        let other = cn.iter().find(|item| item.title == "Other CN").unwrap();
        let dotcom = cn.iter().find(|item| item.title == "Example COM").unwrap();
        assert_eq!(shop.badge.as_deref(), Some("Current Site"));
        assert_eq!(shop.score, 3_501);
        assert_eq!(example.badge.as_deref(), Some("Current Site"));
        assert_eq!(example.score, 3_001);
        assert_eq!(other.badge.as_deref(), Some("Bitwarden"));
        assert!(other.score < 3_000);
        assert_eq!(dotcom.badge.as_deref(), Some("Bitwarden"));
        assert!(shop.score > example.score && example.score > other.score);

        let uk = items_from_logins_for_url(&logins, "", Some("https://news.bbc.co.uk/"));
        let bbc = uk.iter().find(|item| item.title == "BBC").unwrap();
        let news = uk.iter().find(|item| item.title == "BBC News").unwrap();
        let other_uk = uk.iter().find(|item| item.title == "Other UK").unwrap();
        assert_eq!(news.badge.as_deref(), Some("Current Site"));
        assert_eq!(news.score, 3_501);
        assert_eq!(bbc.badge.as_deref(), Some("Current Site"));
        assert_eq!(bbc.score, 3_001);
        assert_eq!(other_uk.badge.as_deref(), Some("Bitwarden"));
        assert!(other_uk.score < 3_000);
    }

    #[test]
    fn localhost_and_ip_hosts_match_exactly_only() {
        let logins = vec![
            sample("local", "Local", "me", &["http://localhost:3000/admin"]),
            sample("sub", "Sub Local", "me", &["http://app.localhost/admin"]),
            sample("loop", "Loopback", "me", &["http://127.0.0.1/login"]),
            sample("other-ip", "Other IP", "me", &["http://127.0.0.2/login"]),
            sample("v6", "IPv6", "me", &["http://[::1]/login"]),
        ];
        let local = items_from_logins_for_url(&logins, "", Some("http://localhost:8080/"));
        assert_eq!(
            local
                .iter()
                .find(|item| item.badge.as_deref() == Some("Current Site"))
                .map(|item| item.title.as_str()),
            Some("Local")
        );
        let ip = items_from_logins_for_url(&logins, "", Some("http://127.0.0.1:9999/a"));
        let loopback = ip.iter().find(|item| item.title == "Loopback").unwrap();
        let other = ip.iter().find(|item| item.title == "Other IP").unwrap();
        assert_eq!(loopback.badge.as_deref(), Some("Current Site"));
        assert_eq!(loopback.score, 3_501);
        assert_eq!(other.badge.as_deref(), Some("Bitwarden"));
        let v6 = items_from_logins_for_url(&logins, "", Some("http://[::1]:8080/"));
        assert_eq!(
            v6.iter()
                .find(|item| item.badge.as_deref() == Some("Current Site"))
                .map(|item| item.title.as_str()),
            Some("IPv6")
        );
    }

    #[test]
    fn empty_bw_filter_lists_current_site_then_the_rest_of_the_vault() {
        let logins = vec![
            sample("sl", "Slack", "octo", &["https://slack.com"]),
            sample("gh", "GitHub", "octo", &["github.com/login"]),
            sample("ex", "Example", "octo", &["https://example.com"]),
        ];
        let items = items_from_logins_for_url(&logins, "   ", Some("https://github.com/settings"));
        assert_eq!(
            items
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            vec!["GitHub", "Example", "Slack"]
        );
        assert_eq!(items[0].badge.as_deref(), Some("Current Site"));
        assert!(items[0].score > items[1].score && items[0].score > items[2].score);
        assert!(
            items[1..]
                .iter()
                .all(|item| item.badge.as_deref() == Some("Bitwarden"))
        );

        let filtered =
            items_from_logins_for_url(&logins, "password", Some("https://github.com/settings"));
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].title, "GitHub");
        assert_eq!(filtered[0].badge.as_deref(), Some("Current Site"));
        assert!(
            filtered[0].secondary_actions.iter().any(|action| {
                action.label == "Copy Username" && action.shortcut_hint == "⌘U"
            })
        );
        assert!(
            filtered[0]
                .secondary_actions
                .iter()
                .any(|action| { action.label == "Copy TOTP" && action.shortcut_hint == "⌘T" })
        );
        match &filtered[0].primary_action {
            ItemAction::ExecutePlugin {
                action_id, payload, ..
            } => {
                assert_eq!(action_id, "copy_password");
                assert_eq!(payload, "gh");
            }
            other => panic!("unexpected primary action {other:?}"),
        }
    }

    #[test]
    fn matches_global_query_requires_keywords_or_active_site() {
        let plugin = BitwardenPlugin::new();
        for query in [
            "bitwarden",
            "Vault",
            "BW",
            "密码库",
            "密码管理",
            "密码管理器",
        ] {
            assert!(plugin.matches_global_query(query), "{query}");
        }
        for query in [
            "password",
            "login",
            "github",
            "hello world",
            "",
            "   ",
            "slack",
        ] {
            assert!(!plugin.matches_global_query(query), "{query}");
        }

        plugin.set_active_browser_url(Some("   ".to_owned()));
        assert!(!plugin.matches_global_query("password"));
        plugin.set_active_browser_url(Some("ftp://github.com/login".to_owned()));
        assert!(!plugin.matches_global_query("password"));
        assert!(plugin.matches_global_query("bw"));
        plugin.set_active_browser_url(None);
        assert!(!plugin.matches_global_query("login"));

        plugin.set_active_browser_url(Some("  https://app.github.com/login?next=%2F  ".to_owned()));
        for query in [
            "password",
            "login",
            "pass",
            "密码",
            "账号",
            "登录",
            "totp",
            "2FA",
            "github",
            "github.com",
            "app.github.com",
            "bitwarden",
        ] {
            assert!(plugin.matches_global_query(query), "{query}");
        }
        for query in ["hello world", "", "   ", "slack", "com", "app"] {
            assert!(!plugin.matches_global_query(query), "{query}");
        }
        plugin.set_active_browser_url(Some(String::new()));
        assert!(!plugin.matches_global_query("password"));
        assert!(!plugin.matches_global_query("github"));
    }

    #[test]
    fn global_login_query_is_an_empty_filter_only_when_untriggered() {
        let active = Some("https://github.com/login");
        let summoned = QueryContext {
            generation: 1,
            raw_query: "password".to_owned(),
            trigger: None,
            terms: "password".to_owned(),
            limit: 20,
        };
        assert_eq!(vault_query_text(&summoned, active), "");
        let triggered = QueryContext {
            generation: 1,
            raw_query: "bw password".to_owned(),
            trigger: Some("bw".to_owned()),
            terms: "password".to_owned(),
            limit: 20,
        };
        assert_eq!(vault_query_text(&triggered, active), "password");
        let site = QueryContext {
            generation: 1,
            raw_query: "github".to_owned(),
            trigger: None,
            terms: "github".to_owned(),
            limit: 20,
        };
        assert_eq!(vault_query_text(&site, active), "github");
        let vault = QueryContext {
            generation: 1,
            raw_query: "密码库".to_owned(),
            trigger: None,
            terms: String::new(),
            limit: 20,
        };
        assert_eq!(vault_query_text(&vault, None), "");
        assert_eq!(vault_query_text(&summoned, None), "password");
    }

    #[test]
    fn search_items_never_include_the_vault_password() {
        let secret = "vault-password-should-not-leak";
        let raw = format!(
            r#"[{{
                "id": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                "name": "GitHub",
                "type": 1,
                "notes": "{secret}",
                "login": {{
                    "username": "octo",
                    "password": "{secret}",
                    "totp": "{secret}",
                    "uris": [{{"uri": "https://github.com/login"}}]
                }}
            }}]"#
        );
        let logins = parse_bw_items(&raw);
        assert_eq!(logins.len(), 1);
        assert!(!format!("{logins:?}").contains(secret));
        let items = items_from_logins_for_url(&logins, "", Some("https://github.com/settings"));
        assert_eq!(items.len(), 1);
        let item = &items[0];
        assert_eq!(item.badge.as_deref(), Some("Current Site"));
        assert!(item.preview_text.is_none());
        assert!(item.path.is_none());
        for field in [
            item.title.as_str(),
            item.subtitle.as_str(),
            item.badge.as_deref().unwrap_or(""),
            item.id.as_str(),
        ] {
            assert!(!field.contains(secret), "{field}");
        }
        let rendered = format!("{item:?}");
        assert!(!rendered.contains(secret));
        let outcome = password_outcome("GitHub", secret, "password");
        assert_eq!(outcome.toast.as_deref(), Some("Copied GitHub password"));
        assert!(!outcome.toast.unwrap().contains(secret));
        assert_eq!(outcome.copy_text.as_deref(), Some(secret));
    }

    #[test]
    fn bw_lookup_includes_homebrew_local_bin_and_windows_dirs() {
        let home = PathBuf::from("/Users/ada");
        let local = PathBuf::from("/Users/ada/AppData/Local");
        let roaming = PathBuf::from("/Users/ada/AppData/Roaming");
        let (dirs, absolute) = bw_search_locations_from(Some(&home), Some(&local), Some(&roaming));
        assert!(
            dirs.iter()
                .any(|path| path == Path::new("/opt/homebrew/bin"))
        );
        assert!(dirs.iter().any(|path| path == Path::new("/usr/local/bin")));
        assert!(
            dirs.iter()
                .any(|path| path == &home.join(".local").join("bin"))
        );
        assert!(dirs.iter().any(|path| path == &local));
        assert!(dirs.iter().any(|path| path == &roaming.join("npm")));
        assert!(
            absolute
                .iter()
                .any(|path| path == Path::new("/opt/homebrew/bin/bw"))
        );
        assert!(
            absolute
                .iter()
                .any(|path| path == Path::new("/usr/local/bin/bw"))
        );
        assert!(
            absolute
                .iter()
                .any(|path| path == &home.join(".local").join("bin").join("bw"))
        );
        assert!(
            absolute
                .iter()
                .any(|path| path == &home.join(".local").join("bin").join("bw.exe"))
        );
        assert!(absolute.iter().any(|path| path == &local.join("bw.exe")));
        assert!(
            absolute
                .iter()
                .any(|path| path == &roaming.join("npm").join("bw.exe"))
        );
        assert!(
            absolute
                .iter()
                .any(|path| path == &roaming.join("npm").join("bw"))
        );
    }
}
