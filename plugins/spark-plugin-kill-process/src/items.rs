use spark_plugin_guest::{ActionKind, ResultItem, Scorer, item_action};

use crate::rows::{
    ProcessRow, cpu_value, format_memory_kb, pid_is_protected_for_os, process_badge,
    process_basename, process_subtitle,
};

const MAX_TERMS: usize = 8;
const EMPTY_QUERY_BASE_SCORE: i64 = 1_000_000;

pub fn items_from_processes_for_os(
    rows: &[ProcessRow],
    query: &str,
    limit: usize,
    os: &str,
) -> Vec<ResultItem> {
    let windows = os.trim().eq_ignore_ascii_case("windows");
    let trimmed = query.trim();
    let mut scorer = ProcessScorer::new(trimmed);
    let mut matched: Vec<(&ProcessRow, String, String, i64, usize)> = Vec::new();

    for (idx, row) in rows.iter().enumerate() {
        if pid_is_protected_for_os(os, row.pid) {
            continue;
        }
        let title = truncate_chars(&process_basename(&row.command), 120);
        let pid_text = row.pid.to_string();
        let Some(relevance) = scorer.score(&pid_text, &title, &row.command) else {
            continue;
        };
        let score = if trimmed.is_empty() {
            EMPTY_QUERY_BASE_SCORE.saturating_sub(idx as i64)
        } else {
            relevance
                .saturating_mul(1_000)
                .saturating_sub(idx.min(999) as i64)
        };
        matched.push((row, title, pid_text, score, idx));
    }

    if !trimmed.is_empty() {
        matched.sort_by(|left, right| {
            right
                .3
                .cmp(&left.3)
                .then_with(|| cpu_value(&right.0.cpu).total_cmp(&cpu_value(&left.0.cpu)))
                .then_with(|| right.0.rss_kb.cmp(&left.0.rss_kb))
                .then_with(|| left.0.pid.cmp(&right.0.pid))
        });
    }

    matched
        .into_iter()
        .take(limit)
        .map(|(row, title, pid, score, _)| process_item(row, title, pid, score, windows))
        .collect()
}

fn process_item(
    row: &ProcessRow,
    title: String,
    pid: String,
    score: i64,
    windows: bool,
) -> ResultItem {
    let subtitle = if windows && cpu_value(&row.cpu) == 0.0 {
        format!("PID {} · {}", row.pid, format_memory_kb(row.rss_kb))
    } else {
        process_subtitle(row)
    };
    let cmd_preview = truncate_chars(&row.command, 260);
    let preview = format!(
        "**{title}** (PID {pid})\n\n\
         - **Memory:** {}\n\
         - **CPU:** {}%\n\
         - **Command:** `{cmd_preview}`\n\
         - **↩:** Graceful Terminate (`SIGTERM`)\n\
         - **⌘⌫:** Force Kill (`SIGKILL`)",
        format_memory_kb(row.rss_kb),
        row.cpu,
    );
    ResultItem {
        id: pid.clone(),
        title,
        subtitle,
        icon_key: "process".to_owned(),
        badge: Some(process_badge(row, windows)),
        path: None,
        preview_text: Some(preview),
        autocomplete: None,
        score,
        primary_action: item_action(
            "term",
            "Terminate (SIGTERM)",
            "↩",
            ActionKind::PluginExecute,
            pid.clone(),
        ),
        secondary_actions: vec![
            item_action(
                "kill",
                "Force Kill (SIGKILL)",
                "⌘⌫",
                ActionKind::PluginExecute,
                pid.clone(),
            ),
            item_action("copy-pid", "Copy PID", "⌘C", ActionKind::CopyText, pid),
            item_action(
                "copy-cmd",
                "Copy Command Line",
                "⇧⌘C",
                ActionKind::CopyText,
                truncate_chars(&row.command, 500),
            ),
        ],
        control: None,
    }
}

pub fn guide_item(title: &str, detail: &str) -> ResultItem {
    ResultItem {
        id: "error".to_owned(),
        title: title.to_owned(),
        subtitle: truncate_chars(detail.trim(), 160),
        icon_key: "process".to_owned(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: item_action("copy", "Copy", "↩", ActionKind::CopyText, title),
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut shortened: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    shortened.push('…');
    shortened
}

struct TermQuery {
    lower: String,
    digits_only: bool,
    scorer: Scorer,
}

struct ProcessScorer {
    terms: Vec<TermQuery>,
}

impl ProcessScorer {
    fn new(query: &str) -> Self {
        let terms = query
            .split_whitespace()
            .take(MAX_TERMS)
            .map(|term| TermQuery {
                lower: term.to_lowercase(),
                digits_only: !term.is_empty() && term.bytes().all(|b| b.is_ascii_digit()),
                scorer: Scorer::new(term),
            })
            .collect();
        Self { terms }
    }

    fn score(&mut self, pid: &str, name: &str, command: &str) -> Option<i64> {
        if self.terms.is_empty() {
            return Some(1);
        }
        let mut total = 0_i64;
        for term in &mut self.terms {
            let mut best = 0_i64;
            if term.digits_only {
                if pid == term.lower {
                    best = best.max(12_000);
                } else if pid.starts_with(&term.lower) {
                    best = best.max(7_000);
                }
            }
            best = best.max(score_field(term, name) * 5);
            best = best.max(score_field(term, command) * 3);
            if best == 0 {
                return None;
            }
            total = total.saturating_add(best);
        }
        Some(total)
    }
}

fn score_field(term: &mut TermQuery, field: &str) -> i64 {
    let field = field.trim();
    if field.is_empty() {
        return 0;
    }
    if field.is_ascii() && term.lower.is_ascii() {
        return score_field_ascii(term, field);
    }
    let lower = field.to_lowercase();
    if lower == term.lower {
        return 1_000;
    }
    if lower.starts_with(&term.lower) {
        return 820;
    }
    for (idx, _) in lower.match_indices(&term.lower) {
        if idx == 0 {
            return 820;
        }
        if let Some(ch) = lower.get(idx..).and_then(|s| s.chars().next())
            && !ch.is_ascii()
        {
            return 700;
        }
        if let Some(prev) = lower.get(..idx).and_then(|s| s.chars().next_back())
            && !prev.is_alphanumeric()
        {
            return 700;
        }
    }
    if lower.contains(&term.lower) {
        return 450;
    }
    term.scorer
        .score(&[field])
        .map_or(0, |s| 100 + s.clamp(0, 300))
}

fn score_field_ascii(term: &mut TermQuery, field: &str) -> i64 {
    let fb = field.as_bytes();
    let tb = term.lower.as_bytes();
    if tb.len() <= fb.len() {
        if fb.len() == tb.len() && fb.eq_ignore_ascii_case(tb) {
            return 1_000;
        }
        if fb[..tb.len()].eq_ignore_ascii_case(tb) {
            return 820;
        }
        let mut found_any = false;
        for (idx, window) in fb.windows(tb.len()).enumerate() {
            if window.eq_ignore_ascii_case(tb) {
                if idx == 0 {
                    return 820;
                }
                if !fb[idx - 1].is_ascii_alphanumeric() {
                    return 700;
                }
                found_any = true;
            }
        }
        if found_any {
            return 450;
        }
    }
    term.scorer
        .score(&[field])
        .map_or(0, |s| 100 + s.clamp(0, 300))
}
