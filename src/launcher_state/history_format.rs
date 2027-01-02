//! Pure formatting and UTF-8 highlight span mapping for `Ctrl+R` query history rows.

use std::time::{SystemTime, UNIX_EPOCH};

use super::super::{HistoryEntryDisplay, PreviewGrepSpanDisplay};

pub(crate) fn map_history_hit(
    hit: spark_core::HistorySearchHit,
    now_ms: i64,
    locale: &str,
) -> HistoryEntryDisplay {
    let meta = crate::runtime_bridge::lookup_trigger_meta(&hit.entry.query);
    let (trigger_badge, trigger_tone) = if meta.kind != "none" {
        let badge = if meta.label.is_empty() {
            meta.kind
        } else {
            meta.label
        };
        let tone = if meta.tone.is_empty() {
            "neutral".to_string()
        } else {
            meta.tone
        };
        (badge, tone)
    } else if let Some(stored) = hit
        .entry
        .trigger_kind
        .as_deref()
        .filter(|tk| !tk.is_empty() && *tk != "none")
    {
        (stored.to_string(), "neutral".to_string())
    } else {
        (String::new(), String::new())
    };
    let frequency_label = if hit.entry.use_count > 1 {
        format!("×{}", hit.entry.use_count)
    } else {
        String::new()
    };
    let segments = build_history_segments(&hit.entry.query, &hit.match_ranges);
    HistoryEntryDisplay {
        id: hit.entry.id.to_string(),
        query: hit.entry.query,
        trigger_badge,
        trigger_tone,
        relative_time: format_relative_history_time(hit.entry.last_used_ms, now_ms, locale),
        frequency_label,
        segments,
    }
}

pub(crate) fn build_history_segments(
    query: &str,
    match_ranges: &[(usize, usize)],
) -> Vec<PreviewGrepSpanDisplay> {
    let mut segments = Vec::new();
    let mut cursor = 0usize;
    for &(start, end) in match_ranges {
        if start > end
            || end > query.len()
            || start < cursor
            || !query.is_char_boundary(start)
            || !query.is_char_boundary(end)
        {
            continue;
        }
        if cursor < start {
            segments.push(PreviewGrepSpanDisplay {
                key: segments.len().to_string(),
                text: sanitize_inline(&query[cursor..start]),
                is_match: false,
            });
        }
        if start < end {
            segments.push(PreviewGrepSpanDisplay {
                key: segments.len().to_string(),
                text: sanitize_inline(&query[start..end]),
                is_match: true,
            });
        }
        cursor = end;
    }
    if cursor < query.len() && query.is_char_boundary(cursor) {
        segments.push(PreviewGrepSpanDisplay {
            key: segments.len().to_string(),
            text: sanitize_inline(&query[cursor..]),
            is_match: false,
        });
    }
    if segments.is_empty() {
        segments.push(PreviewGrepSpanDisplay {
            key: "0".to_string(),
            text: sanitize_inline(query),
            is_match: false,
        });
    }
    segments
}

pub(crate) fn format_relative_history_time(last_used_ms: i64, now_ms: i64, locale: &str) -> String {
    let zh = locale == "zh-CN";
    let elapsed_ms = (now_ms.saturating_sub(last_used_ms)).max(0);
    if elapsed_ms < 45_000 {
        return if zh { "刚刚" } else { "just now" }.to_string();
    }
    if elapsed_ms < 3_600_000 {
        let mins = (elapsed_ms / 60_000).max(1);
        return if zh {
            format!("{mins} 分钟前")
        } else {
            format!("{mins}m ago")
        };
    }
    if elapsed_ms < 86_400_000 {
        let hours = (elapsed_ms / 3_600_000).max(1);
        return if zh {
            format!("{hours} 小时前")
        } else {
            format!("{hours}h ago")
        };
    }
    let days = (elapsed_ms / 86_400_000).max(1);
    if days < 30 {
        return if zh {
            format!("{days} 天前")
        } else {
            format!("{days}d ago")
        };
    }
    let months = (days / 30).max(1);
    if zh {
        format!("{months} 个月前")
    } else {
        format!("{months}mo ago")
    }
}

pub(crate) fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|dur| i64::try_from(dur.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn sanitize_inline(text: &str) -> String {
    if text.contains(['\r', '\n', '\t']) {
        text.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ")
    } else {
        text.to_string()
    }
}
