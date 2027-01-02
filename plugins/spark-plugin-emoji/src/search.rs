use crate::Emoji;
use crate::frecency::FrecencyStore;
use crate::skin_tone::{
    QueryTone, SkinTone, apply_skin_tone, extract_query_tone, supports_skin_tone,
};

pub(crate) struct EmojiHit {
    pub id: String,
    pub base_glyph: &'static str,
    pub glyph: String,
    pub name: &'static str,
    pub subtitle: String,
    pub codepoint: String,
    pub score: i64,
    pub supports_tone: bool,
    pub active_tone: Option<SkinTone>,
    pub recent_uses: u32,
}

pub(crate) fn emoji_title(glyph: &str, name: &str) -> String {
    format!("{glyph}  {name}")
}

pub(crate) fn codepoint_label(glyph: &str) -> String {
    glyph
        .chars()
        .map(|ch| format!("U+{code:04X}", code = u32::from(ch)))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
pub(crate) fn search_emojis(terms: &str, limit: u32) -> Vec<EmojiHit> {
    search_emojis_with(terms, limit, &FrecencyStore::default(), None, 0)
}

pub(crate) fn search_emojis_with(
    terms: &str,
    limit: u32,
    frecency: &FrecencyStore,
    preferred_tone: Option<SkinTone>,
    now_ms: u64,
) -> Vec<EmojiHit> {
    let limit = bounded_limit(limit, 12, 50);
    let (cleaned_terms, query_tone) = extract_query_tone(terms);
    let effective_tone = match query_tone {
        QueryTone::Inherit => preferred_tone,
        QueryTone::DefaultYellow => None,
        QueryTone::Specific(tone) => Some(tone),
    };
    let tone_only_filter = !matches!(query_tone, QueryTone::Inherit);
    let query = cleaned_terms.trim().to_lowercase();
    if query.is_empty() {
        return empty_query_hits(limit, frecency, effective_tone, now_ms, tone_only_filter);
    }
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let mut matched: Vec<(&Emoji, i64)> = crate::catalog::iter()
        .filter(|emoji| !tone_only_filter || supports_skin_tone(emoji.glyph))
        .filter_map(|emoji| {
            score_emoji(emoji, &tokens).map(|base_score| {
                let boost = frecency.bonus(emoji.glyph, now_ms);
                (emoji, base_score + boost)
            })
        })
        .collect();
    matched.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then_with(|| popularity_key(left.0).cmp(&popularity_key(right.0)))
            .then_with(|| left.0.name.cmp(right.0.name))
    });
    matched
        .into_iter()
        .take(limit)
        .map(|(emoji, score)| to_hit(emoji, score, effective_tone, frecency.count(emoji.glyph)))
        .collect()
}

fn empty_query_hits(
    limit: usize,
    frecency: &FrecencyStore,
    effective_tone: Option<SkinTone>,
    now_ms: u64,
    tone_only_filter: bool,
) -> Vec<EmojiHit> {
    let mut candidates: Vec<(&Emoji, i64)> = crate::catalog::iter()
        .filter(|emoji| !tone_only_filter || supports_skin_tone(emoji.glyph))
        .filter_map(|emoji| {
            let bonus = frecency.bonus(emoji.glyph, now_ms);
            if bonus > 0 {
                Some((emoji, 3_000 + bonus))
            } else if emoji.popularity > 0 || tone_only_filter {
                let pop_score = if emoji.popularity > 0 {
                    2_000 - i64::from(emoji.popularity)
                } else {
                    1_000
                };
                Some((emoji, pop_score))
            } else {
                None
            }
        })
        .collect();
    candidates.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then_with(|| popularity_key(left.0).cmp(&popularity_key(right.0)))
            .then_with(|| left.0.name.cmp(right.0.name))
    });
    candidates
        .into_iter()
        .take(limit)
        .map(|(emoji, score)| to_hit(emoji, score, effective_tone, frecency.count(emoji.glyph)))
        .collect()
}

fn to_hit(
    emoji: &Emoji,
    score: i64,
    effective_tone: Option<SkinTone>,
    recent_uses: u32,
) -> EmojiHit {
    let supports_tone = supports_skin_tone(emoji.glyph);
    let active_tone = if supports_tone { effective_tone } else { None };
    let glyph = apply_skin_tone(emoji.glyph, active_tone);
    let codepoint = codepoint_label(&glyph);
    EmojiHit {
        id: format!("emoji-{}", slug(emoji.name)),
        base_glyph: emoji.glyph,
        glyph,
        name: emoji.name,
        subtitle: emoji.keywords.join(" · "),
        codepoint,
        score,
        supports_tone,
        active_tone,
        recent_uses,
    }
}

fn score_emoji(emoji: &Emoji, tokens: &[&str]) -> Option<i64> {
    let mut total = 0;
    let base_no_vs = emoji.glyph.trim_end_matches('\u{FE0F}');
    for token in tokens {
        let score = token_score(emoji, base_no_vs, token);
        if score == 0 {
            return None;
        }
        total += score;
    }
    if total == 0 { None } else { Some(total) }
}

fn token_score(emoji: &Emoji, base_no_vs: &str, token: &str) -> i64 {
    let tok_no_vs = token.trim_end_matches('\u{FE0F}');
    if emoji.glyph == token || (!tok_no_vs.is_empty() && base_no_vs == tok_no_vs) {
        return 500;
    }
    let mut best = match_text_ci(emoji.name, token, 400, 250, 120);
    for keyword in emoji.keywords {
        best = best.max(match_text_ci(keyword, token, 360, 220, 100));
    }
    best
}

fn match_text_ci(haystack: &str, token: &str, exact: i64, prefix: i64, contains: i64) -> i64 {
    if haystack.is_ascii() && token.is_ascii() {
        let hb = haystack.as_bytes();
        let tb = token.as_bytes();
        if tb.len() > hb.len() {
            return 0;
        }
        if hb.len() == tb.len() && hb.eq_ignore_ascii_case(tb) {
            return exact;
        }
        if hb[..tb.len()].eq_ignore_ascii_case(tb) {
            return prefix;
        }
        if hb.windows(tb.len()).any(|w| w.eq_ignore_ascii_case(tb)) {
            return contains;
        }
        return 0;
    }
    if haystack == token {
        exact
    } else if haystack.starts_with(token) {
        prefix
    } else if haystack.contains(token) {
        contains
    } else {
        0
    }
}

fn popularity_key(emoji: &Emoji) -> u16 {
    if emoji.popularity == 0 {
        u16::MAX
    } else {
        emoji.popularity
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn bounded_limit(limit: u32, default: usize, max: usize) -> usize {
    let chosen = if limit == 0 {
        default
    } else {
        usize::try_from(limit).unwrap_or(max)
    };
    chosen.clamp(1, max)
}
