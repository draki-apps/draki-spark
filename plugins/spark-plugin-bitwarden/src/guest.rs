//! Bitwarden search. Passwords are fetched only when a copy action runs.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, ExecRequest, HostApi, ItemAction, PluginInfo, QueryInput,
    ResultItem, SparkGuestPlugin, WasmHost, action_open_url, outcome_copy, outcome_toast,
};

use super::r#match::{best_uri_match, boosted_score, parse_active_http_url};

struct Bitwarden;

#[derive(Clone)]
struct Login {
    id: String,
    name: String,
    username: String,
    uris: Vec<String>,
}

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let triggered = input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty());
    let folded = input.terms.trim().to_ascii_lowercase();
    if !triggered
        && !matches!(
            folded.as_str(),
            "bw" | "bitwarden" | "vault" | "password" | "passwords" | "login" | "密码" | "登录"
        )
    {
        return Ok(Vec::new());
    }
    let status = exec(host, &["status"])?;
    if status.exit_code != 0 {
        return Ok(vec![hint(
            "Bitwarden CLI not found — brew install bitwarden-cli",
        )]);
    }
    let status_text = String::from_utf8_lossy(&status.stdout);
    if status_text.contains("\"locked\"") {
        return Ok(vec![hint(
            "Bitwarden vault locked — run bw unlock and set BW_SESSION",
        )]);
    }
    if status_text.contains("\"unauthenticated\"") {
        return Ok(vec![hint("Bitwarden is not logged in — run bw login")]);
    }
    let listed = exec(host, &["list", "items", "--search", input.terms.trim()])?;
    let logins = parse_items(&String::from_utf8_lossy(&listed.stdout));
    let context = host.get_context().ok();
    let active = context
        .as_ref()
        .and_then(|ctx| ctx.browser_url.as_deref())
        .and_then(parse_active_http_url);
    let mut items = Vec::new();
    for login in logins {
        let site = active
            .as_ref()
            .and_then(|active| best_uri_match(&login.uris, active));
        let textual = if input.terms.trim().is_empty() {
            Some(100)
        } else if login
            .name
            .to_ascii_lowercase()
            .contains(&input.terms.to_ascii_lowercase())
        {
            Some(200)
        } else {
            None
        };
        let Some(score) = boosted_score(
            textual,
            site,
            input.terms.trim().eq_ignore_ascii_case("login"),
        ) else {
            continue;
        };
        let subtitle = if login.username.is_empty() {
            login.uris.first().cloned().unwrap_or_default()
        } else {
            format!(
                "{} · {}",
                login.username,
                login.uris.first().map(String::as_str).unwrap_or("")
            )
        };
        let mut secondary = vec![plugin_action("copy_username", "Copy Username", &login.id)];
        if let Some(uri) = login.uris.first() {
            secondary.push(action_open_url("open-url", uri));
        }
        items.push(ResultItem {
            id: format!("bitwarden:{}", login.id),
            title: login.name.clone(),
            subtitle,
            icon_key: "key".into(),
            badge: Some(if site.is_some() {
                "Current Site".into()
            } else {
                "Bitwarden".into()
            }),
            path: None,
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: plugin_action("copy_password", "Copy Password", &login.id),
            secondary_actions: secondary,
            control: None,
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.score));
    Ok(items)
}

fn plugin_action(id: &str, label: &str, payload: &str) -> ItemAction {
    ItemAction {
        id: id.into(),
        label: label.into(),
        shortcut_hint: "↩".into(),
        icon_key: Some("key".into()),
        kind: ActionKind::PluginExecute,
        target: payload.into(),
        app_name: None,
    }
}

fn hint(title: &str) -> ResultItem {
    ResultItem {
        id: format!("bitwarden:guide:{title}"),
        title: title.into(),
        subtitle: "Passwords are never shown in results".into(),
        icon_key: "key".into(),
        badge: Some("Bitwarden".into()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: plugin_action("hint", "Hint", ""),
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if !valid_id(payload) && action_id != "hint" {
        return Err("refusing an unsafe item id".into());
    }
    let field = match action_id {
        "copy_password" => "password",
        "copy_username" => "username",
        "copy_totp" => "totp",
        "hint" => return Ok(outcome_toast("Open a terminal and finish bw login")),
        other => return Err(format!("unsupported bitwarden action `{other}`")),
    };
    let output = exec(host, &["get", field, payload])?;
    if output.exit_code != 0 {
        return Err(format!("bw get {field} failed"));
    }
    let secret = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if secret.is_empty() {
        return Err(format!("bw get {field} returned an empty value"));
    }
    let mut outcome = outcome_copy(secret.clone());
    outcome.toast = Some(format!("Copied item {field}"));
    outcome.close_launcher = true;
    if outcome
        .toast
        .as_deref()
        .is_some_and(|toast| toast.contains(&secret))
    {
        return Err("refusing to show a password".into());
    }
    Ok(outcome)
}

fn parse_items(text: &str) -> Vec<Login> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|value| {
            if value.get("type").and_then(|kind| kind.as_i64()) != Some(1) {
                return None;
            }
            let id = value
                .get("id")
                .and_then(|id| id.as_str())
                .unwrap_or("")
                .trim();
            if !valid_id(id) {
                return None;
            }
            let name = value
                .get("name")
                .and_then(|name| name.as_str())
                .unwrap_or("Login")
                .trim();
            let login = value.get("login");
            let username = login
                .and_then(|login| login.get("username"))
                .and_then(|name| name.as_str())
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
            Some(Login {
                id: id.to_owned(),
                name: if name.is_empty() {
                    "Login".into()
                } else {
                    name.to_owned()
                },
                username,
                uris,
            })
        })
        .collect()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id.len() <= 128
        && id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
}

fn exec(host: &impl HostApi, args: &[&str]) -> Result<spark_plugin_guest::ExecResponse, String> {
    host.exec_command(&ExecRequest {
        program: "bw".into(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        cwd: None,
        env: Vec::new(),
        stdin: None,
        timeout_ms: Some(20_000),
    })
}

impl SparkGuestPlugin for Bitwarden {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "bitwarden".into(),
            name: "Bitwarden".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Search a Bitwarden vault and copy logins on demand".into(),
            default_trigger: "bw".into(),
            icon_key: "key".into(),
            accent_hex: "#175DDC".into(),
            placeholder: "Search vault".into(),
        }
    }
    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }
    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(Bitwarden);
