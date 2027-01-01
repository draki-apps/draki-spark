//! JWT and certificate result rows.

use spark_plugin_guest::{ActionOutcome, HostApi, QueryInput, ResultItem, action_copy};

use super::format::now_secs;
use super::model::{decode_jwt, inspect_cert_bytes};
use super::preview::{cert_preview, jwt_preview};
use super::scan::{contains_pem_certificate, find_jwt, is_cert_name};

const MAX_CERT_BYTES: u64 = 4 * 1024 * 1024;

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    let triggered = matches!(trigger.to_ascii_lowercase().as_str(), "jwt" | "cert");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let text = input.terms.trim();
    let global =
        find_jwt(text).is_some() || contains_pem_certificate(text) || wants_selected(host, text);
    if !triggered && !global {
        return Ok(Vec::new());
    }
    let now = i64::try_from(host.now_unix_ms() / 1000).unwrap_or_else(|_| now_secs());
    let items = if contains_pem_certificate(text) {
        cert_text_items(text.as_bytes(), now)
    } else if let Some(token) = find_jwt(text) {
        match decode_jwt(token, now) {
            Some(decoded) => jwt_rows(&decoded),
            None => vec![hint(
                "Unable to decode JWT",
                "The token is not a valid header.payload.signature",
            )],
        }
    } else {
        selected_cert_items(host, now)?
    };
    Ok(limit(items, input.limit))
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    match action_id {
        "copy" => Ok(ActionOutcome {
            close_launcher: false,
            toast: Some("Copied".into()),
            copy_text: Some(payload.into()),
            open_url: None,
            replace_query: None,
            refresh_results: false,
        }),
        "hint" => Ok(ActionOutcome {
            close_launcher: false,
            toast: Some("Paste a JWT or choose a .pem/.crt/.cer/.der file".into()),
            copy_text: None,
            open_url: None,
            replace_query: None,
            refresh_results: false,
        }),
        other => Err(format!("unsupported jwt-cert action `{other}`")),
    }
}

pub fn preview_path(
    host: &impl HostApi,
    path: &str,
) -> Result<Option<spark_plugin_guest::PreviewDocument>, String> {
    if !is_cert_name(path) {
        return Ok(None);
    }
    let stat = host.fs_stat(path)?;
    if !stat.is_file || stat.size > MAX_CERT_BYTES {
        return Ok(None);
    }
    let bytes = host.fs_read_bytes(path)?;
    let now = i64::try_from(host.now_unix_ms() / 1000).unwrap_or_else(|_| now_secs());
    let summary = inspect_cert_bytes(&bytes, now).map_err(|err| err.to_string())?;
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
    Ok(Some(spark_plugin_guest::PreviewDocument {
        path: path.into(),
        name,
        kind: "certificate".into(),
        language: "markdown".into(),
        summary: summary.status.clone(),
        markdown: cert_preview(&summary),
        entries: Vec::new(),
        truncated: false,
        image_path: String::new(),
        width: 0,
        height: 0,
        page: 0,
        page_count: 1,
        duration_ms: 0,
    }))
}

fn cert_text_items(bytes: &[u8], now: i64) -> Vec<ResultItem> {
    match inspect_cert_bytes(bytes, now) {
        Ok(summary) => vec![cert_row(&summary, None)],
        Err(err) => vec![hint("Unable to inspect certificate", &err.to_string())],
    }
}

fn selected_cert_items(host: &impl HostApi, now: i64) -> Result<Vec<ResultItem>, String> {
    let context = host.get_context()?;
    let mut items = Vec::new();
    for path in context.selected_files {
        if !is_cert_name(&path) {
            continue;
        }
        let bytes = match host.fs_read_bytes(&path) {
            Ok(bytes) => bytes,
            Err(err) => {
                items.push(hint(
                    "Unable to inspect certificate",
                    &format!("{path}: {err}"),
                ));
                continue;
            }
        };
        match inspect_cert_bytes(&bytes, now) {
            Ok(summary) => items.push(cert_row(&summary, Some(&path))),
            Err(err) => items.push(hint(
                "Unable to inspect certificate",
                &format!("{path}: {err}"),
            )),
        }
    }
    if items.is_empty() {
        items.push(hint(
            "Paste a JWT or a certificate",
            "Paste a JWT (eyJ...) or select a .pem/.crt/.cer file",
        ));
    }
    Ok(items)
}

fn jwt_rows(decoded: &super::model::DecodedJwt) -> Vec<ResultItem> {
    let mut items = vec![row(
        "jwt-cert:summary",
        format!("{} · {}", decoded.alg, decoded.expiry),
        decoded.sub.as_deref().unwrap_or("JWT"),
        Some(decoded.badge.clone()),
        2_000,
        decoded.payload_json.clone(),
        Some(jwt_preview(decoded)),
    )];
    if let Some(sub) = &decoded.sub {
        items.push(claim("sub", sub, 1_900));
    }
    if let Some(iss) = &decoded.iss {
        items.push(claim("iss", iss, 1_800));
    }
    items
}

fn cert_row(summary: &super::model::CertSummary, path: Option<&str>) -> ResultItem {
    let title = summary
        .subject_cn
        .clone()
        .unwrap_or_else(|| summary.subject_dn.clone());
    let mut item = row(
        "jwt-cert:cert",
        title,
        &summary.status,
        Some(summary.badge.clone()),
        1_700,
        summary.fingerprint_sha256.clone(),
        Some(cert_preview(summary)),
    );
    item.path = path.map(str::to_owned);
    item.secondary_actions = vec![action_copy("copy-pem", summary.pem.clone())];
    item
}

fn claim(key: &str, value: &str, score: i64) -> ResultItem {
    row(
        &format!("jwt-cert:{key}"),
        value.to_owned(),
        key,
        Some(key.to_owned()),
        score,
        value.to_owned(),
        None,
    )
}

fn hint(title: &str, subtitle: &str) -> ResultItem {
    row(
        "jwt-cert:hint",
        title.to_owned(),
        subtitle,
        None,
        1,
        title.to_owned(),
        None,
    )
}

fn row(
    id: &str,
    title: String,
    subtitle: &str,
    badge: Option<String>,
    score: i64,
    copy: String,
    preview: Option<String>,
) -> ResultItem {
    ResultItem {
        id: id.into(),
        title,
        subtitle: subtitle.into(),
        icon_key: "key".into(),
        badge,
        path: None,
        preview_text: preview,
        autocomplete: None,
        score,
        primary_action: action_copy("copy", copy),
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn wants_selected(host: &impl HostApi, text: &str) -> bool {
    let folded = text.to_ascii_lowercase();
    let keyword = folded.contains("cert") || folded.contains("证书");
    host.get_context().ok().is_some_and(|ctx| {
        ctx.selected_files.iter().any(|path| is_cert_name(path)) && (keyword || text.is_empty())
    })
}

fn limit(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    items
}
