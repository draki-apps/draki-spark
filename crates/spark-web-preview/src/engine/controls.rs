use super::PreviewItem;

pub(super) fn on_off(v: bool) -> &'static str {
    if v { "ON" } else { "OFF" }
}

pub(super) fn strip_trigger<'a>(text: &'a str, trigger: &str) -> Option<&'a str> {
    let head = text.get(..trigger.len())?;
    if !head.eq_ignore_ascii_case(trigger) {
        return None;
    }
    let rest = text.get(trigger.len()..)?;
    let first = rest.chars().next()?;
    if first == ' ' || first == '\t' {
        Some(rest.trim_start())
    } else {
        None
    }
}

pub(super) fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        text.get(prefix.len()..)
    } else {
        None
    }
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}...")
    } else {
        text.to_string()
    }
}

pub(super) fn web_search_item(engine: &str, trigger: &str, query: &str) -> PreviewItem {
    let q = if query.trim().is_empty() {
        "draki gpui"
    } else {
        query.trim()
    };
    let url = if trigger == "gh" {
        format!("https://github.com/search?q={}", q.replace(' ', "+"))
    } else {
        format!("https://www.google.com/search?q={}", q.replace(' ', "+"))
    };
    PreviewItem {
        id: format!("web:{trigger}"),
        title: format!("Search {engine} for \"{q}\""),
        subtitle: url.clone(),
        badge: engine.to_string(),
        icon_key: if trigger == "gh" { "github" } else { "globe" }.to_string(),
        swatch_hex: String::new(),
        primary_action: "copy".to_string(),
        payload: url.clone(),
        copy_text: url.clone(),
        preview_title: format!("{engine} Search"),
        preview_subtitle: format!("Trigger `{trigger} `"),
        preview_body: format!("Query: {q}\nURL:   {url}"),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score: 2_000,
    }
}

pub(super) fn control_toggle(
    key: &str,
    title: &str,
    subtitle: &str,
    icon_key: &str,
    on: bool,
    keywords: &'static [&'static str],
) -> (PreviewItem, &'static [&'static str]) {
    let item = PreviewItem {
        id: format!("sys:{key}"),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        badge: if on { "ON" } else { "OFF" }.to_string(),
        icon_key: icon_key.to_string(),
        swatch_hex: String::new(),
        primary_action: "control".to_string(),
        payload: key.to_string(),
        copy_text: format!("{title}: {}", on_off(on)),
        preview_title: title.to_string(),
        preview_subtitle: "Live Inline System Control".to_string(),
        preview_body: format!(
            "Control: {title}\nState:   {}\n\nClick the inline switch or press Enter / Space to toggle live without closing the launcher.",
            on_off(on)
        ),
        preview_path: String::new(),
        control_kind: "toggle".to_string(),
        control_key: key.to_string(),
        control_on: on,
        control_value: on_off(on).to_string(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score: 9_000,
    };
    (item, keywords)
}

pub(super) fn control_choices(
    key: &str,
    title: &str,
    subtitle: &str,
    icon_key: &str,
    current: &str,
    choices: (&str, &str, &str),
    keywords: &'static [&'static str],
) -> (PreviewItem, &'static [&'static str]) {
    let item = PreviewItem {
        id: format!("sys:{key}"),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        badge: current.to_string(),
        icon_key: icon_key.to_string(),
        swatch_hex: String::new(),
        primary_action: "control".to_string(),
        payload: key.to_string(),
        copy_text: format!("{title}: {current}"),
        preview_title: title.to_string(),
        preview_subtitle: "Live Inline Choice Control".to_string(),
        preview_body: format!(
            "Control: {title}\nCurrent: {current}\nOptions: {} · {} · {}\n\nClick any option chip inline or press Enter to cycle.",
            choices.0, choices.1, choices.2
        ),
        preview_path: String::new(),
        control_kind: "choices".to_string(),
        control_key: key.to_string(),
        control_on: false,
        control_value: current.to_string(),
        choice_a: choices.0.to_string(),
        choice_b: choices.1.to_string(),
        choice_c: choices.2.to_string(),
        score: 9_000,
    };
    (item, keywords)
}
