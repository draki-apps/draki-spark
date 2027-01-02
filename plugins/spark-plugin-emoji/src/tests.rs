use std::cell::RefCell;
use std::collections::HashMap;

use spark_plugin_guest::{ActionKind, HostApi, ItemControl, QueryInput};

use super::guest::{execute_with, query_with};
use super::search::{EmojiHit, codepoint_label, emoji_title, search_emojis};
use super::skin_tone::{SkinTone, apply_skin_tone, supports_skin_tone};

#[derive(Default)]
struct MockKvHost {
    now_ms: u64,
    kv: RefCell<HashMap<String, String>>,
}

impl HostApi for MockKvHost {
    fn now_unix_ms(&self) -> u64 {
        self.now_ms
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.borrow().get(key).cloned()
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        self.kv
            .borrow_mut()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }
}

fn query_input(terms: &str, limit: u32) -> QueryInput {
    QueryInput {
        raw_query: format!("em {terms}"),
        trigger: Some("em".into()),
        terms: terms.into(),
        limit,
    }
}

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
    assert_eq!(emoji_title(&hits[0].glyph, hits[0].name), "😀  Grinning");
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
    assert_eq!(emoji_title(&rocket.glyph, rocket.name), "🚀  Rocket");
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

#[test]
fn primary_action_is_paste_with_copy_secondary() {
    let host = MockKvHost::default();
    let items = query_with(&host, query_input("rocket", 5)).unwrap();
    let rocket = &items[0];
    assert_eq!(rocket.primary_action.kind, ActionKind::PasteText);
    assert_eq!(rocket.primary_action.target, "🚀");
    assert_eq!(rocket.secondary_actions[0].id, "copy");
    assert_eq!(rocket.secondary_actions[0].kind, ActionKind::CopyText);
    assert_eq!(rocket.secondary_actions[0].target, "🚀");
    assert!(rocket.control.is_none());
}

#[test]
fn kv_frecency_persists_and_boosts_empty_and_matching_queries() {
    let host = MockKvHost {
        now_ms: 1_700_000_000_000,
        kv: RefCell::new(HashMap::new()),
    };
    let outcome = execute_with(&host, "record-use", "🐛").unwrap();
    assert!(outcome.refresh_results);
    assert_eq!(outcome.copy_text.as_deref(), Some("🐛"));

    // Non-popular emoji (`popularity == 0`) now leads empty query thanks to KV frecency!
    let empty_items = query_with(&host, query_input("", 12)).unwrap();
    assert!(empty_items[0].title.starts_with("🐛"));
    assert_eq!(empty_items[0].badge.as_deref(), Some("Recent"));
    assert_eq!(empty_items[0].primary_action.kind, ActionKind::PasteText);

    // Among matching items (`"heart"` matches Heart, Orange Heart, Purple Heart, etc.),
    // boosting `"💜"` lifts Purple Heart above default Heart!
    for _ in 0..3 {
        execute_with(&host, "use", "💜").unwrap();
    }
    let hearts = query_with(&host, query_input("heart", 10)).unwrap();
    assert!(hearts[0].title.starts_with("💜"));
    assert_eq!(hearts[0].badge.as_deref(), Some("Frequent"));
}

#[test]
fn skin_tone_modifiers_work_via_kv_choices_secondary_actions_and_query_tokens() {
    assert!(supports_skin_tone("👋"));
    assert!(supports_skin_tone("✌️"));
    assert!(supports_skin_tone("🙏"));
    assert!(!supports_skin_tone("🚀"));
    assert!(!supports_skin_tone("😀"));
    assert_eq!(apply_skin_tone("✌️", Some(SkinTone::Medium)), "✌🏽");

    let host = MockKvHost {
        now_ms: 10_000,
        kv: RefCell::new(HashMap::new()),
    };
    let wave_items = query_with(&host, query_input("wave", 5)).unwrap();
    let wave = &wave_items[0];
    assert_eq!(wave.primary_action.target, "👋");
    assert!(
        wave.secondary_actions
            .iter()
            .any(|a| a.kind == ActionKind::PasteText && a.target == "👋🏽")
    );
    match &wave.control {
        Some(ItemControl::Choices(choices)) => {
            assert_eq!(choices.selected, "default");
            assert_eq!(choices.options.len(), 6);
        }
        other => panic!("expected skin-tone choices control, got {other:?}"),
    }

    // Persist Medium-Dark skin tone via `set-skin-tone` control action.
    let out = execute_with(&host, "set-skin-tone", "medium-dark|👋").unwrap();
    assert_eq!(out.copy_text.as_deref(), Some("👋🏾"));
    assert!(out.refresh_results);

    let toned_wave = &query_with(&host, query_input("wave", 5)).unwrap()[0];
    assert_eq!(toned_wave.primary_action.kind, ActionKind::PasteText);
    assert_eq!(toned_wave.primary_action.target, "👋🏾");
    assert_eq!(toned_wave.secondary_actions[0].kind, ActionKind::CopyText);
    assert_eq!(toned_wave.secondary_actions[0].target, "👋🏾");

    // Query-level tone override (`tone:light`) overrides KV tone cleanly for that query,
    // while non-human emojis like Rocket remain unmodified.
    let light_thumbs = &query_with(&host, query_input("thumbs up tone:light", 5)).unwrap()[0];
    assert_eq!(light_thumbs.primary_action.target, "👍🏻");
    let rocket = &query_with(&host, query_input("rocket", 5)).unwrap()[0];
    assert_eq!(rocket.primary_action.target, "🚀");
}
