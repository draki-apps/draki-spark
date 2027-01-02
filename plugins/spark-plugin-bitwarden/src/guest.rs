//! Bitwarden search. Passwords and TOTP seeds are fetched only when a copy action runs.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, ExecRequest, HostApi, ItemAction, PluginInfo, QueryInput,
    ResultItem, SparkGuestPlugin, WasmHost, action_open_url, outcome_copy, outcome_toast,
};

use super::hints::{
    classify_cli_failure, install_cli_hint, login_hint, mentions_missing_session,
    mentions_unauthenticated, missing_session_hint,
};
use super::r#match::{best_uri_match, boosted_score, parse_active_http_url};

struct Bitwarden;

#[derive(Clone)]
struct Login {
    id: String,
    name: String,
    username: String,
    uris: Vec<String>,
    has_totp: bool,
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
    let context = host.get_context().ok();
    let os = context.as_ref().map_or("macos", |ctx| ctx.os.as_str());

    let status = match exec(host, &["status"]) {
        Ok(res) => res,
        Err(err) => return Ok(vec![classify_cli_failure(&err, os)]),
    };
    let status_stdout = String::from_utf8_lossy(&status.stdout);
    let status_stderr = String::from_utf8_lossy(&status.stderr);
    if status_stdout.contains("\"unauthenticated\"")
        || status_stderr.contains("\"unauthenticated\"")
        || mentions_unauthenticated(&status_stdout)
        || mentions_unauthenticated(&status_stderr)
    {
        return Ok(vec![login_hint()]);
    }
    if status_stdout.contains("\"locked\"")
        || status_stderr.contains("\"locked\"")
        || mentions_missing_session(&status_stdout)
        || mentions_missing_session(&status_stderr)
    {
        return Ok(vec![missing_session_hint(os)]);
    }
    if status.exit_code != 0 {
        return Ok(vec![install_cli_hint(os)]);
    }

    let search_term = input.terms.trim();
    let search_arg = format!("--search={search_term}");
    let listed = match exec(host, &["list", "items", &search_arg, "--nointeraction"]) {
        Ok(res) => res,
        Err(err) => return Ok(vec![classify_cli_failure(&err, os)]),
    };
    let listed_stdout = String::from_utf8_lossy(&listed.stdout);
    let listed_stderr = String::from_utf8_lossy(&listed.stderr);
    if listed.exit_code != 0 || !listed_stdout.trim_start().starts_with('[') {
        if mentions_unauthenticated(&listed_stdout) || mentions_unauthenticated(&listed_stderr) {
            return Ok(vec![login_hint()]);
        }
        return Ok(vec![missing_session_hint(os)]);
    }

    let logins = parse_items(&listed_stdout);
    let active = context
        .as_ref()
        .and_then(|ctx| ctx.browser_url.as_deref())
        .and_then(parse_active_http_url);
    let mut items = Vec::new();
    for login in logins {
        let site = active
            .as_ref()
            .and_then(|active| best_uri_match(&login.uris, active));
        let textual = score_login_text(&login, search_term);
        let Some(score) = boosted_score(textual, site, search_term.eq_ignore_ascii_case("login"))
        else {
            continue;
        };
        let subtitle = format_login_subtitle(&login);
        let mut secondary = vec![plugin_action(
            "copy_username",
            "Copy Username",
            "⌘U",
            &login.id,
        )];
        if login.has_totp {
            secondary.push(plugin_action("copy_totp", "Copy TOTP", "⌘T", &login.id));
        }
        if let Some(uri) = login.uris.first() {
            secondary.push(action_open_url("open-url", uri));
        }
        let badge = if site.is_some() {
            "Current Site"
        } else if login.has_totp {
            "Bitwarden · 2FA"
        } else {
            "Bitwarden"
        };
        items.push(ResultItem {
            id: format!("bitwarden:{}", login.id),
            title: login.name.clone(),
            subtitle,
            icon_key: "key".into(),
            badge: Some(badge.into()),
            path: None,
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: plugin_action("copy_password", "Copy Password", "↩", &login.id),
            secondary_actions: secondary,
            control: None,
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.score));
    Ok(items)
}

fn score_login_text(login: &Login, terms: &str) -> Option<i64> {
    if terms.is_empty() {
        return Some(100);
    }
    if (terms.eq_ignore_ascii_case("totp")
        || terms.eq_ignore_ascii_case("2fa")
        || terms.eq_ignore_ascii_case("otp"))
        && login.has_totp
    {
        return Some(240);
    }
    if login.name.eq_ignore_ascii_case(terms) {
        Some(260)
    } else if starts_with_ascii_icase(&login.name, terms) {
        Some(230)
    } else if contains_ascii_icase(&login.name, terms) {
        Some(200)
    } else if contains_ascii_icase(&login.username, terms)
        || login.uris.iter().any(|u| contains_ascii_icase(u, terms))
    {
        Some(170)
    } else {
        None
    }
}

fn starts_with_ascii_icase(hay: &str, needle: &str) -> bool {
    hay.as_bytes()
        .get(..needle.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle.as_bytes()))
}

fn contains_ascii_icase(hay: &str, needle: &str) -> bool {
    let nb = needle.as_bytes();
    if nb.is_empty() {
        return true;
    }
    hay.as_bytes()
        .windows(nb.len())
        .any(|window| window.eq_ignore_ascii_case(nb))
}

fn format_login_subtitle(login: &Login) -> String {
    let host = login.uris.first().map_or("", String::as_str);
    let mut parts = Vec::new();
    if !login.username.is_empty() {
        parts.push(login.username.as_str());
    }
    if !host.is_empty() {
        parts.push(host);
    }
    if login.has_totp {
        parts.push("TOTP");
    }
    parts.join(" · ")
}

fn plugin_action(id: &str, label: &str, hint: &str, payload: &str) -> ItemAction {
    ItemAction {
        id: id.into(),
        label: label.into(),
        shortcut_hint: hint.into(),
        icon_key: Some("key".into()),
        kind: ActionKind::PluginExecute,
        target: payload.into(),
        app_name: None,
    }
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if action_id == "hint" {
        return Ok(outcome_toast(
            "Run `bw unlock --raw` in a terminal and export BW_SESSION for Spark",
        ));
    }
    if !valid_id(payload) {
        return Err("refusing an unsafe item id".into());
    }
    let field = match action_id {
        "copy_password" => "password",
        "copy_username" => "username",
        "copy_totp" => "totp",
        other => return Err(format!("unsupported bitwarden action `{other}`")),
    };
    let output = exec(host, &["get", field, payload, "--nointeraction"])?;
    if output.exit_code != 0 {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let combined = format!("{stdout}\n{stderr}");
        if mentions_missing_session(&combined) {
            return Err(
                "Bitwarden vault locked or BW_SESSION missing — unlock and export BW_SESSION"
                    .into(),
            );
        }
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
            let has_totp = login
                .and_then(|login| login.get("totp"))
                .and_then(|totp| totp.as_str())
                .is_some_and(|totp| !totp.trim().is_empty());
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
                has_totp,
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
