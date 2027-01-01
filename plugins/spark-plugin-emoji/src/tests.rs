use super::search::{EmojiHit, codepoint_label, emoji_title, search_emojis};

fn first(terms: &str) -> EmojiHit {
    search_emojis(terms, 12).into_iter().next().expect("hit")
}

#[test]
fn catalog_is_large_unique_and_bilingual() {
    assert!(crate::catalog::len() >= 150);
    let mut glyphs = std::collections::BTreeSet::new();
    let mut names = std::collections::BTreeSet::new();
    let mut popular = Vec::new();
    for emoji in crate::catalog::iter() {
        assert!(
            glyphs.insert(emoji.glyph),
            "duplicate glyph {}",
            emoji.glyph
        );
        assert!(names.insert(emoji.name), "duplicate name {}", emoji.name);
        assert!(!emoji.keywords.is_empty());
        assert!(
            emoji
                .keywords
                .iter()
                .any(|kw| kw.chars().any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch)))
        );
        if emoji.popularity > 0 {
            popular.push(emoji.popularity);
        }
    }
    popular.sort_unstable();
    assert_eq!(popular, (1..=12).collect::<Vec<_>>());
}

#[test]
fn empty_query_returns_popular_dozen() {
    let hits = search_emojis("", 12);
    assert_eq!(hits.len(), 12);
    assert_eq!(hits[0].name, "Grinning");
    assert_eq!(hits[0].glyph, "😀");
    assert_eq!(emoji_title(hits[0].glyph, hits[0].name), "😀  Grinning");
    assert!(hits[0].score > hits[11].score);
    assert_eq!(search_emojis("   ", 3).len(), 3);
    assert!(
        hits.iter()
            .all(|hit| !hit.id.is_empty() && !hit.subtitle.is_empty() && !hit.codepoint.is_empty())
    );
}

#[test]
fn ranks_exact_above_prefix_and_substring() {
    let rocket = first("rocket");
    assert_eq!(rocket.name, "Rocket");
    assert_eq!(rocket.glyph, "🚀");
    assert_eq!(rocket.codepoint, "U+1F680");
    assert!(rocket.subtitle.contains("rocket"));
    assert!(rocket.subtitle.contains("火箭"));
    assert_eq!(emoji_title(rocket.glyph, rocket.name), "🚀  Rocket");
    assert_eq!(first("roc").name, "Rocket");
    assert_eq!(first("cket").name, "Rocket");
    assert_eq!(first("火箭").name, "Rocket");
    assert_eq!(first("火").name, "Fire");
    assert_eq!(first("对勾").name, "Check");
    assert_eq!(first("spark").name, "Sparkles");
    assert_eq!(first("火花").name, "Sparkles");
    assert_eq!(first("heart").name, "Heart");
    assert_eq!(first("爱心").name, "Heart");
    assert_eq!(first("bug").name, "Bug");
    assert_eq!(first("虫子").name, "Bug");
    assert_eq!(first("command").name, "Command");
    assert_eq!(first("mac").name, "Command");
    assert_eq!(first("star").name, "Star");
    let star_score = first("star").score;
    let stars = search_emojis("star", 20);
    let struck = stars
        .iter()
        .find(|hit| hit.name == "Star Struck")
        .expect("struck");
    assert!(star_score > struck.score);
}

#[test]
fn codepoints_cover_symbols_and_sequences() {
    assert_eq!(codepoint_label("⌘"), "U+2318");
    assert_eq!(codepoint_label("✅"), "U+2705");
    assert!(codepoint_label("❤️").contains("U+2764"));
    let tools = first("tools");
    assert_eq!(tools.name, "Tools");
    assert!(tools.codepoint.contains(' '));
}
