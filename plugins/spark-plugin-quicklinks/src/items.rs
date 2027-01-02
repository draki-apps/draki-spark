//! Quicklink search rows.

use spark_plugin_guest::{
    ActionKind, HostApi, QueryInput, ResultItem, Scorer, action_copy, action_open_path,
    action_open_url,
};

use super::store::{QuicklinkEntry, decode_entries, resolve};

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    if !trigger.is_empty() && !trigger.eq_ignore_ascii_case("ql") {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let home = context.home_dir.as_deref();
    let path = format!(
        "{}/quicklinks.json",
        context.config_dir.trim_end_matches(['/', '\\'])
    );
    let entries = match host.fs_read_bytes(&path) {
        Ok(bytes) => decode_entries(&bytes)?,
        Err(_) => super::store::default_entries(),
    };
    let text = input.terms.trim();
    let mut items = if text.is_empty() {
        entries
            .iter()
            .map(|entry| item(entry, resolve(&entry.url_template, None, home), 1))
            .collect()
    } else if let Some((keyword, arg)) = split_keyword(text) {
        match entries
            .iter()
            .find(|entry| entry.keyword.eq_ignore_ascii_case(keyword))
        {
            Some(entry) => vec![item(
                entry,
                resolve(&entry.url_template, Some(arg), home),
                9_200,
            )],
            None => scored(&entries, text, home),
        }
    } else {
        scored(&entries, text, home)
    };
    let limit = usize::try_from(input.limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    Ok(items)
}

fn scored(entries: &[QuicklinkEntry], query: &str, home: Option<&str>) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(query);
    let mut items = Vec::new();
    for entry in entries {
        let Some(score) = scorer.score(&[
            entry.name.as_str(),
            entry.keyword.as_str(),
            entry.url_template.as_str(),
        ]) else {
            continue;
        };
        items.push(item(entry, resolve(&entry.url_template, None, home), score));
    }
    items
}

fn item(entry: &QuicklinkEntry, target: super::store::Resolved, score: i64) -> ResultItem {
    let is_safe_url = !target.is_path && !is_dangerous_url_scheme(&target.value);
    let primary = if target.is_path {
        action_open_path(&entry.id, target.value.clone())
    } else if is_safe_url {
        action_open_url(&entry.id, target.value.clone())
    } else {
        action_copy(&entry.id, target.value.clone())
    };
    ResultItem {
        id: format!("ql:{}", entry.id),
        title: entry.name.clone(),
        subtitle: target.value.clone(),
        icon_key: "globe".into(),
        badge: Some(if entry.keyword.is_empty() {
            "Link".into()
        } else {
            entry.keyword.clone()
        }),
        path: target.is_path.then(|| target.value.clone()),
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: primary,
        secondary_actions: vec![spark_plugin_guest::item_action(
            "copy-url",
            "Copy URL",
            "⌘C",
            ActionKind::CopyText,
            target.value,
        )],
        control: None,
    }
}

fn is_dangerous_url_scheme(url: &str) -> bool {
    let Some(colon) = url.find(':') else {
        return false;
    };
    // Strip ASCII whitespace/control bytes inside the scheme prefix without allocating.
    let mut buf = [0_u8; 16];
    let mut len = 0_usize;
    for ch in url[..colon].chars() {
        if ch.is_control() || ch.is_whitespace() {
            continue;
        }
        if !ch.is_ascii() || len >= buf.len() {
            return false;
        }
        buf[len] = (ch as u8).to_ascii_lowercase();
        len += 1;
    }
    matches!(&buf[..len], b"javascript" | b"vbscript" | b"data" | b"blob")
}

fn split_keyword(input: &str) -> Option<(&str, &str)> {
    let (keyword, arg) = input.split_once(char::is_whitespace)?;
    if keyword.is_empty() {
        None
    } else {
        Some((keyword, arg.trim()))
    }
}
