use crate::query::{
    Gloss, ParsedTranslation, TranslateAction, TranslateHit, TranslateQuery, deepl_url,
    google_translate_url,
};

pub(crate) fn usage_hits() -> Vec<TranslateHit> {
    vec![TranslateHit {
        id: "tr-usage".into(),
        title: "Translate text".into(),
        subtitle: "Auto zh-CN ↔ en · explicit: en:ja hello".into(),
        badge: Some("TR".into()),
        preview: Some("en:ja hello".into()),
        action: TranslateAction::Copy("en:ja hello".into()),
        source_copy: None,
        score: 100,
    }]
}

pub(crate) fn build_translate_hits(
    query: &TranslateQuery,
    translation: Option<&ParsedTranslation>,
    glosses: &[Gloss],
    fetch_error: Option<&str>,
    limit: u32,
) -> Vec<TranslateHit> {
    let mut head = Vec::new();
    match translation {
        Some(parsed) if parsed.warning => {
            head.push(TranslateHit::new(
                "tr-warning",
                "Translation unavailable",
                &parsed.text,
                Some("LIMIT".into()),
                TranslateAction::Copy(parsed.text.clone()),
                600,
            ));
        }
        Some(parsed) => {
            head.push(
                TranslateHit::new(
                    "tr-main",
                    &parsed.text,
                    &format!("{} → {} · MyMemory", query.source, query.target),
                    Some(format!("{}→{}", query.source, query.target)),
                    TranslateAction::Copy(parsed.text.clone()),
                    1_000,
                )
                .with_source_copy(query.text.clone()),
            );
            for (index, gloss) in glosses.iter().enumerate() {
                let subtitle = match &gloss.example {
                    Some(example) => {
                        format!("({}) {} · e.g. {example}", gloss.part, gloss.definition)
                    }
                    None => format!("({}) {}", gloss.part, gloss.definition),
                };
                head.push(TranslateHit::new(
                    &format!("tr-def-{index}"),
                    &format!("{} · {}", query.text, gloss.part),
                    &subtitle,
                    Some("EN".into()),
                    TranslateAction::Copy(gloss.definition.clone()),
                    900 - index as i64,
                ));
            }
            for (index, alt) in parsed.alternatives.iter().enumerate() {
                head.push(TranslateHit::new(
                    &format!("tr-alt-{index}"),
                    alt,
                    &format!("Alternative · {} → {}", query.source, query.target),
                    Some("ALT".into()),
                    TranslateAction::Copy(alt.clone()),
                    800 - index as i64,
                ));
            }
        }
        None => {
            let subtitle =
                fetch_error.unwrap_or("Offline or rate-limited. Open a translator instead.");
            head.push(TranslateHit::new(
                "tr-offline",
                "Translation unavailable",
                subtitle,
                Some("OFFLINE".into()),
                TranslateAction::Copy(subtitle.to_string()),
                500,
            ));
        }
    }
    let fallbacks = fallback_hits(query);
    apply_limit(head, fallbacks, bounded_limit(limit, 8, 12))
}

pub(crate) fn fallback_hits(query: &TranslateQuery) -> Vec<TranslateHit> {
    let direction = format!("{} → {}", query.source, query.target);
    vec![
        TranslateHit::new(
            "tr-google",
            "Open in Google Translate",
            &direction,
            Some("WEB".into()),
            TranslateAction::OpenUrl(google_translate_url(query)),
            200,
        )
        .with_preview(query.text.clone()),
        TranslateHit::new(
            "tr-deepl",
            "Open in DeepL",
            &direction,
            Some("WEB".into()),
            TranslateAction::OpenUrl(deepl_url(query)),
            190,
        )
        .with_preview(query.text.clone()),
    ]
}

impl TranslateHit {
    fn new(
        id: &str,
        title: &str,
        subtitle: &str,
        badge: Option<String>,
        action: TranslateAction,
        score: i64,
    ) -> Self {
        let preview = match &action {
            TranslateAction::Copy(text) => Some(text.clone()),
            TranslateAction::OpenUrl(_) => None,
        };
        Self {
            id: id.into(),
            title: one_line(title, 90),
            subtitle: one_line(subtitle, 140),
            badge,
            preview,
            action,
            source_copy: None,
            score,
        }
    }

    fn with_source_copy(mut self, source: String) -> Self {
        self.source_copy = Some(source);
        self
    }

    fn with_preview(mut self, preview: String) -> Self {
        self.preview = Some(preview);
        self
    }
}

pub(crate) fn apply_limit(
    head: Vec<TranslateHit>,
    tail: Vec<TranslateHit>,
    limit: usize,
) -> Vec<TranslateHit> {
    if head.len() + tail.len() <= limit {
        let mut out = head;
        out.extend(tail);
        return out;
    }
    if limit <= tail.len() {
        let mut out = Vec::new();
        if let Some(primary) = head.into_iter().next() {
            out.push(primary);
        }
        let rest = limit.saturating_sub(out.len());
        out.extend(tail.into_iter().take(rest));
        return out;
    }
    let keep_head = limit - tail.len();
    let mut out = head;
    out.truncate(keep_head);
    out.extend(tail);
    out
}

pub(crate) fn bounded_limit(limit: u32, default: usize, max: usize) -> usize {
    let chosen = if limit == 0 {
        default
    } else {
        usize::try_from(limit).unwrap_or(max)
    };
    chosen.clamp(1, max)
}

pub(crate) fn one_line(value: &str, max_chars: usize) -> String {
    let flat = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (index, ch) in flat.chars().enumerate() {
        if index >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}
