use crate::Emoji;

pub(crate) struct EmojiHit {
    pub id: String,
    pub glyph: &'static str,
    pub name: &'static str,
    pub subtitle: String,
    pub codepoint: String,
    pub score: i64,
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

pub(crate) fn search_emojis(terms: &str, limit: u32) -> Vec<EmojiHit> {
    let limit = bounded_limit(limit, 12, 50);
    let query = terms.trim().to_lowercase();
    if query.is_empty() {
        let mut popular: Vec<&Emoji> = crate::catalog::iter()
            .filter(|emoji| emoji.popularity > 0)
            .collect();
        popular.sort_by_key(|emoji| emoji.popularity);
        return popular
            .into_iter()
            .take(limit)
            .map(|emoji| to_hit(emoji, 2_000 - i64::from(emoji.popularity)))
            .collect();
    }
    let tokens: Vec<&str> = query.split_whitespace().collect();
    let mut matched: Vec<(&Emoji, i64)> = crate::catalog::iter()
        .filter_map(|emoji| score_emoji(emoji, &tokens).map(|score| (emoji, score)))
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
        .map(|(emoji, score)| to_hit(emoji, score))
        .collect()
}

fn to_hit(emoji: &Emoji, score: i64) -> EmojiHit {
    EmojiHit {
        id: format!("emoji-{}", slug(emoji.name)),
        glyph: emoji.glyph,
        name: emoji.name,
        subtitle: emoji.keywords.join(" · "),
        codepoint: codepoint_label(emoji.glyph),
        score,
    }
}

fn score_emoji(emoji: &Emoji, tokens: &[&str]) -> Option<i64> {
    let mut total = 0;
    for token in tokens {
        let score = token_score(emoji, token);
        if score == 0 {
            return None;
        }
        total += score;
    }
    if total == 0 { None } else { Some(total) }
}

fn token_score(emoji: &Emoji, token: &str) -> i64 {
    if emoji.glyph == token {
        return 500;
    }
    let name = emoji.name.to_ascii_lowercase();
    let mut best = match_text(&name, token, 400, 250, 120);
    for keyword in emoji.keywords {
        let lowered = keyword.to_ascii_lowercase();
        best = best.max(match_text(&lowered, token, 360, 220, 100));
    }
    best
}

fn match_text(haystack: &str, token: &str, exact: i64, prefix: i64, contains: i64) -> i64 {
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
