//! Bitwarden CLI search. Passwords are fetched only when a copy action runs.

use std::path::PathBuf;
use std::sync::Arc;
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
}

impl BitwardenPlugin {
    pub(crate) fn new() -> Self {
        Self {
            cache: Arc::new(util::Cache::new(Duration::from_secs(180))),
        }
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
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
                items_from_logins(&logins, util::search_text(ctx))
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
    util::find_executable(
        &["bw"],
        &[
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ],
        &[
            PathBuf::from("/opt/homebrew/bin/bw"),
            PathBuf::from("/usr/local/bin/bw"),
        ],
    )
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
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for login in logins {
        let uri_blob = login.uris.join(" ");
        let Some(score) = scorer.score(&[
            login.name.as_str(),
            login.username.as_str(),
            uri_blob.as_str(),
        ]) else {
            continue;
        };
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
            badge: Some("Bitwarden".to_owned()),
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: "bitwarden".to_owned(),
                action_id: "copy_password".to_owned(),
                payload: login.id.clone(),
            },
            secondary,
        }));
    }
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
}
