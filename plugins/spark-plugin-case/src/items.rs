use std::collections::HashSet;

use crate::format::styles;

pub(crate) const TRIGGER: &str = "case";

pub(crate) enum CaseAction {
    CopyText { text: String },
    CompleteQuery { query: String },
}

pub(crate) struct CaseItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub icon_key: String,
    pub badge: Option<String>,
    pub preview_text: Option<String>,
    pub score: i64,
    pub primary_action: CaseAction,
}

pub(crate) fn case_items(text: &str) -> Vec<CaseItem> {
    let words = crate::tokenize::tokenize(text);
    if words.is_empty() {
        return vec![hint_item()];
    }
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for (index, style) in styles(&words).into_iter().enumerate() {
        if !seen.insert(style.text.clone()) {
            continue;
        }
        let text = style.text;
        items.push(CaseItem {
            id: format!("case-converter:{}", style.key),
            title: text.clone(),
            subtitle: style.subtitle.to_owned(),
            icon_key: "code".to_owned(),
            preview_text: Some(text.clone()),
            badge: Some(style.badge.to_owned()),
            score: 1_000 - index as i64 * 10,
            primary_action: CaseAction::CopyText { text },
        });
    }
    items
}

fn hint_item() -> CaseItem {
    CaseItem {
        id: "case-converter:hint".to_owned(),
        title: "Type text to convert case".to_owned(),
        subtitle: "Try helloWorld, my_var, or HTTP-Server".to_owned(),
        icon_key: "code".to_owned(),
        preview_text: None,
        badge: Some(format!("{TRIGGER} ")),
        score: 1,
        primary_action: CaseAction::CompleteQuery {
            query: format!("{TRIGGER} "),
        },
    }
}

pub(crate) fn run_query(trigger: Option<&str>, terms: &str, cancelled: bool) -> Vec<CaseItem> {
    if cancelled {
        return Vec::new();
    }
    let triggered = trigger.is_some_and(|value| value.eq_ignore_ascii_case(TRIGGER));
    if !triggered {
        return Vec::new();
    }
    case_items(terms)
}

pub(crate) fn run_execute(action_id: &str, cancelled: bool) -> Result<(), String> {
    if cancelled {
        return Err("cancelled".to_string());
    }
    Err(format!("unsupported case action `{action_id}`"))
}
