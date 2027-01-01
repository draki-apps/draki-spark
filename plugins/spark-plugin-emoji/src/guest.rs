use spark_plugin_guest::ActionKind;
use spark_plugin_guest::{
    HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost, item_action,
};

use super::search::{EmojiHit, emoji_title, search_emojis};

struct EmojiPlugin;

fn copy_action(id: &str, label: &str, hint: &str, text: &str) -> spark_plugin_guest::ItemAction {
    item_action(id, label, hint, ActionKind::CopyText, text)
}

fn to_item(hit: EmojiHit) -> ResultItem {
    ResultItem {
        id: hit.id,
        title: emoji_title(hit.glyph, hit.name),
        subtitle: hit.subtitle,
        icon_key: "sparkle".into(),
        badge: None,
        path: None,
        preview_text: Some(hit.glyph.into()),
        autocomplete: None,
        score: hit.score,
        primary_action: copy_action("copy", "Copy", "↩", hit.glyph),
        secondary_actions: vec![copy_action(
            "copy-codepoint",
            "Copy Codepoint",
            "⌘C",
            &hit.codepoint,
        )],
        control: None,
    }
}

impl SparkGuestPlugin for EmojiPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "emoji".into(),
            name: "Emoji".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Search and copy Unicode emoji and symbols".into(),
            default_trigger: "em".into(),
            icon_key: "sparkle".into(),
            accent_hex: "#F59E0B".into(),
            placeholder: "Search emoji, e.g. rocket or 火箭".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(
        action_id: String,
        _payload: String,
    ) -> Result<spark_plugin_guest::ActionOutcome, String> {
        Err(format!("unsupported action `{action_id}`"))
    }
}

fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    Ok(search_emojis(&input.terms, input.limit)
        .into_iter()
        .map(to_item)
        .collect())
}

spark_plugin_guest::export_spark_plugin!(EmojiPlugin);
