//! QR query rows backed by the host cache and desktop.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, QueryInput, ResultItem, action_copy, action_exec,
    action_open_path, action_reveal, item_action,
};
use url::Url;

use super::png::{PNG_SIG, cache_key, render_png};

const MAX_QR_BYTES: usize = 2900;

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    let triggered = trigger.eq_ignore_ascii_case("qr");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let text = input.terms.trim();
    let payload = if triggered {
        if text.is_empty() {
            browser_url(host)
        } else {
            Some(text.to_owned())
        }
    } else if let Some(rest) = qr_command(text) {
        if rest.is_empty() {
            browser_url(host)
        } else {
            Some(rest)
        }
    } else {
        looks_like_url(text)
    };
    let Some(content) = payload else {
        return Ok(if triggered || qr_command(text).is_some() {
            vec![hint(
                "Enter URL or text for QR Code",
                "Type a URL, Wi-Fi string, or any text. Empty qr uses the active browser tab.",
            )]
        } else {
            Vec::new()
        });
    };
    if content.len() > MAX_QR_BYTES {
        return Ok(vec![hint(
            "QR text is too long",
            &format!(
                "{len} bytes is over the {MAX_QR_BYTES}-byte scan limit.",
                len = content.len()
            ),
        )]);
    }
    Ok(vec![render_item(
        host,
        &content,
        triggered && text.is_empty(),
    )?])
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
        "save-desktop" => save_desktop(host, payload),
        "preview" => preview_or_save(host, payload),
        other => Err(format!("unsupported qr action `{other}`")),
    }
}

fn render_item(host: &impl HostApi, content: &str, active_tab: bool) -> Result<ResultItem, String> {
    let code = qrcode::QrCode::new(content.as_bytes()).map_err(|_| "encode qr".to_owned())?;
    let bytes = render_png(&code);
    let context = host.get_context()?;
    let key = cache_key(content);
    let path = format!(
        "{}/spark/qr/{key:016x}.png",
        context.cache_dir.trim_end_matches(['/', '\\']),
    );
    host.fs_write_bytes(&path, &bytes, false)?;
    let ascii = code
        .render::<qrcode::render::unicode::Dense1x2>()
        .quiet_zone(true)
        .module_dimensions(1, 1)
        .build();
    let title = if active_tab {
        let tab = context.browser_title.unwrap_or_default();
        if tab.trim().is_empty() {
            format!("QR Code · {}", host_or_text(content))
        } else {
            format!("QR Code · {}", truncate(&tab, 80))
        }
    } else {
        format!("QR Code · {}", host_or_text(content))
    };
    let badge = if active_tab {
        "Active Tab"
    } else if starts_with_ascii_ci(content, "wifi:") {
        "Wi-Fi"
    } else if looks_like_url(content).is_some() {
        "URL"
    } else {
        "Text"
    };
    Ok(ResultItem {
        id: format!("qr-code:{:016x}", cache_key(content)),
        title,
        subtitle: format!(
            "{} · Press ↩ to save PNG to Desktop",
            truncate(content, 140)
        ),
        icon_key: "qrcode".into(),
        badge: Some(badge.into()),
        path: Some(path.clone()),
        preview_text: Some(format!(
            "### QR Code\n\n`{}`\n\n{}",
            truncate(&content.replace('`', "'"), 240),
            truncate(&ascii, 1800)
        )),
        autocomplete: None,
        score: if active_tab { 1_600 } else { 1_250 },
        primary_action: action_exec("save-desktop", "Save QR to Desktop", path.clone()),
        secondary_actions: vec![
            item_action(
                "copy-text",
                "Copy Text / URL",
                "⌘C",
                ActionKind::CopyText,
                content,
            ),
            item_action(
                "copy-qr",
                "Copy ASCII QR",
                "⇧⌘C",
                ActionKind::CopyText,
                ascii,
            ),
            action_reveal("reveal", path.clone()),
            action_open_path("open-external", path),
        ],
        control: None,
    })
}

fn preview_or_save(host: &impl HostApi, payload: &str) -> Result<ActionOutcome, String> {
    let trimmed = payload.trim();
    if !trimmed.is_empty() && host.fs_read_bytes(trimmed).is_ok() {
        return save_desktop(host, trimmed);
    }
    let target = if trimmed.is_empty() {
        browser_url(host).unwrap_or_default()
    } else {
        trimmed.to_owned()
    };
    if target.is_empty() {
        return Err("enter a URL or text to generate a QR code".into());
    }
    Ok(ActionOutcome {
        close_launcher: false,
        toast: None,
        copy_text: None,
        open_url: None,
        replace_query: Some(format!("qr {target}")),
        refresh_results: false,
    })
}

fn save_desktop(host: &impl HostApi, payload: &str) -> Result<ActionOutcome, String> {
    let trimmed = payload.trim();
    let bytes = match host.fs_read_bytes(trimmed) {
        Ok(existing) if existing.starts_with(PNG_SIG) => existing,
        Ok(_) => return Err("qr image is not a PNG".into()),
        Err(_) => {
            let content = if trimmed.is_empty() {
                browser_url(host)
                    .ok_or_else(|| "enter a URL or text to generate a QR code".to_owned())?
            } else {
                trimmed.to_owned()
            };
            if content.len() > MAX_QR_BYTES {
                return Err(format!(
                    "{} bytes is over the {MAX_QR_BYTES}-byte scan limit",
                    content.len()
                ));
            }
            let code =
                qrcode::QrCode::new(content.as_bytes()).map_err(|_| "encode qr".to_owned())?;
            render_png(&code)
        }
    };
    let context = host.get_context()?;
    let Some(desktop) = context.desktop_dir.filter(|dir| !dir.trim().is_empty()) else {
        let fallback_copy = if trimmed.is_empty() {
            browser_url(host).unwrap_or_default()
        } else {
            trimmed.to_owned()
        };
        return Ok(ActionOutcome {
            close_launcher: true,
            toast: Some("Copied QR path (Desktop folder unavailable)".into()),
            copy_text: Some(fallback_copy),
            open_url: None,
            replace_query: None,
            refresh_results: false,
        });
    };
    let desktop = desktop.trim_end_matches(['/', '\\']);
    let mut dest = format!("{desktop}/Spark QR.png");
    if host.fs_stat(&dest).map(|stat| stat.exists).unwrap_or(false) {
        for index in 2..100 {
            let candidate = format!("{desktop}/Spark QR ({index}).png");
            if !host
                .fs_stat(&candidate)
                .map(|stat| stat.exists)
                .unwrap_or(false)
            {
                dest = candidate;
                break;
            }
        }
    }
    host.fs_write_bytes(&dest, &bytes, false)?;
    let name = dest.rsplit(['/', '\\']).next().unwrap_or("Spark QR.png");
    Ok(ActionOutcome {
        close_launcher: true,
        toast: Some(format!("Saved {name} to Desktop")),
        copy_text: None,
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

fn browser_url(host: &impl HostApi) -> Option<String> {
    host.get_context()
        .ok()
        .and_then(|ctx| ctx.browser_url)
        .filter(|url| !url.trim().is_empty())
}

pub fn looks_like_url(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let candidate =
        if starts_with_ascii_ci(trimmed, "http://") || starts_with_ascii_ci(trimmed, "https://") {
            trimmed.to_owned()
        } else if starts_with_ascii_ci(trimmed, "www.") {
            format!("https://{trimmed}")
        } else {
            return None;
        };
    let parsed = Url::parse(&candidate).ok()?;
    let host = parsed.host_str()?;
    (host.eq_ignore_ascii_case("localhost") || host.contains('.')).then_some(candidate)
}

fn starts_with_ascii_ci(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn qr_command(query: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    for prefix in ["qr code", "qr-code", "qr_code", "qrcode", "qr"] {
        if let Some(rest) = boundary_prefix(query, prefix) {
            return Some(rest.to_owned());
        }
    }
    for prefix in ["生成二维码", "二维码", "扫码"] {
        if let Some(rest) = boundary_prefix(query, prefix) {
            return Some(rest.to_owned());
        }
    }
    if query.chars().count() <= 16 && (query.contains("二维码") || query.contains("扫码")) {
        return Some(String::new());
    }
    None
}

fn boundary_prefix<'a>(query: &'a str, prefix: &str) -> Option<&'a str> {
    let matched = if prefix.is_ascii() {
        query.len() >= prefix.len()
            && query
                .as_bytes()
                .iter()
                .zip(prefix.as_bytes())
                .all(|(actual, expected)| actual.to_ascii_lowercase() == *expected)
    } else {
        query.starts_with(prefix)
    };
    if !matched {
        return None;
    }
    let rest = query.get(prefix.len()..)?;
    if rest.is_empty() || rest.starts_with(char::is_whitespace) {
        Some(rest.trim())
    } else {
        None
    }
}

fn host_or_text(value: &str) -> String {
    looks_like_url(value)
        .as_deref()
        .and_then(|url| Url::parse(url).ok())
        .and_then(|parsed| parsed.host_str().map(str::to_owned))
        .unwrap_or_else(|| truncate(value.trim(), 48))
}

fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_owned()
    } else {
        value.chars().take(max).collect()
    }
}

fn hint(title: &str, subtitle: &str) -> ResultItem {
    ResultItem {
        id: "qr-code:hint".into(),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "qrcode".into(),
        badge: Some("qr".into()),
        path: None,
        preview_text: Some(format!("### QR Code\n\n{subtitle}")),
        autocomplete: None,
        score: 1,
        primary_action: action_copy("copy", title),
        secondary_actions: Vec::new(),
        control: None,
    }
}
