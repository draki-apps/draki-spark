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
    let lower_trigger = trigger.to_ascii_lowercase();
    let is_jwt_trigger = lower_trigger == "jwt";
    let is_cert_trigger = lower_trigger == "cert";
    let triggered = is_jwt_trigger || is_cert_trigger;
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let text = input.terms.trim();
    let found_jwt = find_jwt(text);
    let has_pem = contains_pem_certificate(text);
    let global = found_jwt.is_some() || has_pem || wants_selected(host, text);
    if !triggered && !global {
        return Ok(Vec::new());
    }
    let now = resolve_now(host);
    let items = if has_pem {
        cert_text_items(text.as_bytes(), now)
    } else if let Some(token) = found_jwt.as_deref() {
        match decode_jwt(token, now) {
            Some(decoded) => jwt_rows(&decoded),
            None => vec![hint(
                "Unable to decode JWT",
                "The token is not a valid header.payload.signature",
            )],
        }
    } else if is_jwt_trigger && !text.is_empty() && !is_cert_keyword(text) {
        match decode_jwt(text, now) {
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

fn resolve_now(host: &impl HostApi) -> i64 {
    let ms = host.now_unix_ms();
    if ms > 0 {
        i64::try_from(ms / 1000).unwrap_or_else(|_| now_secs())
    } else {
        now_secs()
    }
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
        "copy" | "copy-pem" => Ok(ActionOutcome {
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
    if host.is_canceled() || !is_cert_name(path) {
        return Ok(None);
    }
    let stat = host.fs_stat(path)?;
    if !stat.exists || !stat.is_file || stat.size == 0 || stat.size > MAX_CERT_BYTES {
        return Ok(None);
    }
    let bytes = host.fs_read_bytes(path)?;
    let now = resolve_now(host);
    let summary =
        inspect_cert_bytes(&bytes, now).map_err(|err| redact_path(&err.to_string(), path))?;
    let name = file_name(path).to_owned();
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
        Ok(summary) => vec![cert_row(&summary, None, 0)],
        Err(err) => vec![hint("Unable to inspect certificate", &err.to_string())],
    }
}

fn selected_cert_items(host: &impl HostApi, now: i64) -> Result<Vec<ResultItem>, String> {
    let Ok(context) = host.get_context() else {
        return Ok(vec![hint(
            "Paste a JWT or a certificate",
            "Paste a JWT (eyJ...) or select a .pem/.crt/.cer file",
        )]);
    };
    let mut items = Vec::new();
    for (index, path) in context.selected_files.iter().enumerate() {
        if !is_cert_name(path) {
            continue;
        }
        let label = file_name(path);
        match host.fs_stat(path) {
            Ok(stat) if !stat.exists || !stat.is_file => {
                items.push(hint(
                    "Unable to inspect certificate",
                    &format!("{label}: file not found"),
                ));
                continue;
            }
            Ok(stat) if stat.size > MAX_CERT_BYTES => {
                items.push(hint(
                    "Unable to inspect certificate",
                    &format!("{label}: certificate exceeds 4 MiB limit"),
                ));
                continue;
            }
            Ok(_) => {}
            Err(err) => {
                let clean = redact_path(&err, path);
                items.push(hint(
                    "Unable to inspect certificate",
                    &format!("{label}: {clean}"),
                ));
                continue;
            }
        }
        let bytes = match host.fs_read_bytes(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                let clean = redact_path(&err, path);
                items.push(hint(
                    "Unable to inspect certificate",
                    &format!("{label}: {clean}"),
                ));
                continue;
            }
        };
        match inspect_cert_bytes(&bytes, now) {
            Ok(summary) => items.push(cert_row(&summary, Some(path), index)),
            Err(err) => {
                let clean = redact_path(&err.to_string(), path);
                items.push(hint(
                    "Unable to inspect certificate",
                    &format!("{label}: {clean}"),
                ));
            }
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

fn cert_row(summary: &super::model::CertSummary, path: Option<&str>, index: usize) -> ResultItem {
    let title = summary
        .subject_cn
        .clone()
        .unwrap_or_else(|| summary.subject_dn.clone());
    let id = if index == 0 {
        "jwt-cert:cert".to_owned()
    } else {
        format!("jwt-cert:cert:{index}")
    };
    let mut item = row(
        &id,
        title,
        &summary.status,
        Some(summary.badge.clone()),
        1_700 - index as i64 * 10,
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

fn is_cert_keyword(text: &str) -> bool {
    let folded = text.to_ascii_lowercase();
    folded.contains("cert") || folded.contains("证书") || folded.contains("x509")
}

fn wants_selected(host: &impl HostApi, text: &str) -> bool {
    let keyword = is_cert_keyword(text);
    host.get_context().ok().is_some_and(|ctx| {
        ctx.selected_files.iter().any(|path| is_cert_name(path)) && (keyword || text.is_empty())
    })
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn redact_path(message: &str, path: &str) -> String {
    if path.is_empty() {
        return message.to_owned();
    }
    message.replace(path, file_name(path))
}

fn limit(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    items
}
