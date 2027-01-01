//! Snippet search rows.

use serde::Deserialize;
use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, QueryInput, ResultItem, Scorer, action_exec, action_paste,
};

#[derive(Debug, Deserialize)]
struct SnippetFile {
    snippets: Vec<Snippet>,
}

#[derive(Debug, Clone, Deserialize)]
struct Snippet {
    id: String,
    name: String,
    #[serde(default)]
    keywords: Vec<String>,
    body: String,
}

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    if !trigger.is_empty() && !trigger.eq_ignore_ascii_case("snip") {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let path = format!(
        "{}/snippets.json",
        context.config_dir.trim_end_matches(['/', '\\'])
    );
    let snippets = match host.fs_read_bytes(&path) {
        Ok(bytes) => decode(&bytes)?,
        Err(_) => defaults(),
    };
    let (date, time) = clock(host);
    let mut scorer = Scorer::new(input.terms.trim());
    let mut items = Vec::new();
    for snippet in &snippets {
        let expanded = super::template::render(&snippet.body, &Default::default(), &date, &time);
        let interactive = super::template::has_placeholders(&snippet.body);
        let keywords = snippet.keywords.join(" ");
        let Some(score) = scorer.score(&[
            snippet.name.as_str(),
            keywords.as_str(),
            snippet.body.as_str(),
            expanded.as_str(),
        ]) else {
            continue;
        };
        let primary = if interactive {
            action_exec("fill", "Fill…", snippet.id.clone())
        } else {
            action_paste(&snippet.id, expanded.clone())
        };
        items.push(ResultItem {
            id: format!("snippets:{}", snippet.id),
            title: snippet.name.clone(),
            subtitle: truncate(&expanded, 80),
            icon_key: "snippet".into(),
            badge: Some(if interactive {
                "Fill…".into()
            } else {
                "Snippet".into()
            }),
            path: None,
            preview_text: Some(truncate(&expanded, 240)),
            autocomplete: None,
            score,
            primary_action: primary,
            secondary_actions: vec![spark_plugin_guest::item_action(
                "copy",
                "Copy Snippet",
                "⌘C",
                ActionKind::CopyText,
                expanded,
            )],
            control: None,
        });
    }
    let limit = usize::try_from(input.limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    Ok(items)
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    if action_id != "fill" && action_id != "expand" {
        return Err(format!("unsupported snippets action `{action_id}`"));
    }
    let context = host.get_context()?;
    let path = format!(
        "{}/snippets.json",
        context.config_dir.trim_end_matches(['/', '\\'])
    );
    let snippets = match host.fs_read_bytes(&path) {
        Ok(bytes) => decode(&bytes)?,
        Err(_) => defaults(),
    };
    let snippet = snippets
        .into_iter()
        .find(|snippet| snippet.id == payload)
        .ok_or_else(|| format!("snippet `{payload}` was not found"))?;
    let (date, time) = clock(host);
    let expanded = super::template::render(&snippet.body, &Default::default(), &date, &time);
    Ok(ActionOutcome {
        close_launcher: true,
        toast: Some(format!("Copied {}", snippet.name)),
        copy_text: Some(expanded),
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

fn decode(bytes: &[u8]) -> Result<Vec<Snippet>, String> {
    if let Ok(file) = serde_json::from_slice::<SnippetFile>(bytes) {
        return Ok(file.snippets);
    }
    serde_json::from_slice(bytes).map_err(|err| err.to_string())
}

fn defaults() -> Vec<Snippet> {
    vec![
        snip("date", "Date", &["date"], "{date}"),
        snip("now", "Now", &["now"], "{datetime}"),
        snip("shrug", "Shrug", &["shrug"], "¯\\_(ツ)_/¯"),
    ]
}

fn snip(id: &str, name: &str, keywords: &[&str], body: &str) -> Snippet {
    Snippet {
        id: id.into(),
        name: name.into(),
        keywords: keywords.iter().map(|k| (*k).to_owned()).collect(),
        body: body.into(),
    }
}

fn clock(host: &impl HostApi) -> (String, String) {
    let ms = host.now_unix_ms();
    if ms == 0 {
        return ("1970-01-01".into(), "00:00:00".into());
    }
    let secs = ms / 1000;
    let days = secs / 86_400;
    let time = secs % 86_400;
    let (year, month, day) = civil(days as i64);
    (
        format!("{year:04}-{month:02}-{day:02}"),
        format!(
            "{:02}:{:02}:{:02}",
            time / 3600,
            (time % 3600) / 60,
            time % 60
        ),
    )
}

fn civil(mut z: i64) -> (i32, u32, u32) {
    z += 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = (if month <= 2 { y + 1 } else { y }) as i32;
    (year, month, day)
}

fn truncate(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        value.to_owned()
    } else {
        value.chars().take(max).collect()
    }
}

#[allow(dead_code)]
fn _paste(text: String) -> spark_plugin_guest::ItemAction {
    action_paste("paste", text)
}
