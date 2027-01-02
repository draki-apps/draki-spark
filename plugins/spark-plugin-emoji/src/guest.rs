use spark_plugin_guest::{
    ActionKind, ActionOutcome, ChoicesControl, ControlChoice, HostApi, ItemAction, ItemControl,
    PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost, item_action, outcome_copy,
};

use crate::frecency::{
    FrecencyStore, load_preferred_skin_tone, resolve_catalog_glyph, save_preferred_skin_tone,
};
use crate::search::{EmojiHit, emoji_title, search_emojis_with};
use crate::skin_tone::{SkinTone, apply_skin_tone};

struct EmojiPlugin;

fn paste_action(id: &str, label: &str, hint: &str, text: &str) -> ItemAction {
    ItemAction {
        id: id.into(),
        label: label.into(),
        shortcut_hint: hint.into(),
        icon_key: Some("paste".into()),
        kind: ActionKind::PasteText,
        target: text.into(),
        app_name: None,
    }
}

fn copy_action(id: &str, label: &str, hint: &str, text: &str) -> ItemAction {
    ItemAction {
        id: id.into(),
        label: label.into(),
        shortcut_hint: hint.into(),
        icon_key: Some("copy".into()),
        kind: ActionKind::CopyText,
        target: text.into(),
        app_name: None,
    }
}

fn exec_action(id: &str, label: &str, hint: &str, payload: &str) -> ItemAction {
    item_action(id, label, hint, ActionKind::PluginExecute, payload)
}

fn skin_tone_control(hit: &EmojiHit) -> Option<ItemControl> {
    if !hit.supports_tone {
        return None;
    }
    let selected = hit.active_tone.map_or("default", SkinTone::code).to_owned();
    let mut options = Vec::with_capacity(6);
    options.push(ControlChoice {
        value: "default".into(),
        label: hit.base_glyph.into(),
        action: exec_action(
            "set-skin-tone",
            "Default Skin Tone",
            "",
            &format!("default|{}", hit.base_glyph),
        ),
    });
    for tone in SkinTone::ALL {
        let toned = apply_skin_tone(hit.base_glyph, Some(tone));
        options.push(ControlChoice {
            value: tone.code().into(),
            label: toned,
            action: exec_action(
                "set-skin-tone",
                tone.label(),
                "",
                &format!("{}|{}", tone.code(), hit.base_glyph),
            ),
        });
    }
    Some(ItemControl::Choices(ChoicesControl { selected, options }))
}

fn secondary_actions_for(hit: &EmojiHit) -> Vec<ItemAction> {
    let mut actions = vec![copy_action("copy", "Copy", "⌘C", &hit.glyph)];
    if hit.supports_tone {
        if hit.active_tone.is_some() {
            actions.push(paste_action(
                "tone-default",
                &format!("Paste {} Default", hit.base_glyph),
                "",
                hit.base_glyph,
            ));
        }
        for tone in SkinTone::ALL {
            if hit.active_tone == Some(tone) {
                continue;
            }
            let toned = apply_skin_tone(hit.base_glyph, Some(tone));
            actions.push(paste_action(
                &format!("tone-{}", tone.code()),
                &format!("Paste {toned} {}", tone.label()),
                "",
                &toned,
            ));
        }
    }
    actions.push(copy_action(
        "copy-codepoint",
        "Copy Codepoint",
        "",
        &hit.codepoint,
    ));
    actions.push(exec_action("record-use", "Pin to Top", "", hit.base_glyph));
    actions
}

fn to_item(hit: EmojiHit) -> ResultItem {
    let control = skin_tone_control(&hit);
    let secondary_actions = secondary_actions_for(&hit);
    let badge = if hit.recent_uses >= 3 {
        Some("Frequent".into())
    } else if hit.recent_uses > 0 {
        Some("Recent".into())
    } else if hit.supports_tone {
        hit.active_tone.map(|tone| tone.swatch().into())
    } else {
        None
    };
    ResultItem {
        id: hit.id,
        title: emoji_title(&hit.glyph, hit.name),
        subtitle: hit.subtitle,
        icon_key: "sparkle".into(),
        badge,
        path: None,
        preview_text: Some(hit.glyph.clone()),
        autocomplete: None,
        score: hit.score,
        primary_action: paste_action("paste", "Paste", "↩", &hit.glyph),
        secondary_actions,
        control,
    }
}

pub(crate) fn query_with(
    host: &impl HostApi,
    input: QueryInput,
) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let now_ms = host.now_unix_ms();
    let frecency = FrecencyStore::load(host);
    let preferred_tone = load_preferred_skin_tone(host);
    Ok(
        search_emojis_with(&input.terms, input.limit, &frecency, preferred_tone, now_ms)
            .into_iter()
            .map(to_item)
            .collect(),
    )
}

pub(crate) fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    match action_id {
        "use" | "record-use" | "pin" => {
            let now_ms = host.now_unix_ms();
            let mut store = FrecencyStore::load(host);
            let canonical = store
                .record_use(payload, now_ms)
                .ok_or_else(|| "unknown emoji".to_owned())?;
            store.save(host)?;
            let preferred_tone = load_preferred_skin_tone(host);
            let rendered = apply_skin_tone(canonical, preferred_tone);
            let mut outcome = outcome_copy(rendered.clone());
            outcome.toast = Some(format!("Copied {rendered} and boosted in recents"));
            outcome.refresh_results = true;
            Ok(outcome)
        }
        "set-skin-tone" => {
            let (tone_raw, glyph_opt) = match payload.split_once('|') {
                Some((tone_part, glyph_part)) => (tone_part.trim(), Some(glyph_part.trim())),
                None => (payload.trim(), None),
            };
            let tone = if matches!(
                tone_raw.to_ascii_lowercase().as_str(),
                "" | "default" | "none" | "0"
            ) {
                None
            } else {
                Some(
                    SkinTone::from_code(tone_raw)
                        .ok_or_else(|| format!("invalid skin tone `{tone_raw}`"))?,
                )
            };
            save_preferred_skin_tone(host, tone)?;
            let mut copy_rendered = None;
            if let Some(raw_glyph) = glyph_opt.filter(|g| !g.is_empty())
                && let Some(canonical) = resolve_catalog_glyph(raw_glyph)
            {
                let mut store = FrecencyStore::load(host);
                store.record_use(canonical, host.now_unix_ms());
                let _ = store.save(host);
                copy_rendered = Some(apply_skin_tone(canonical, tone));
            }
            let label = tone.map_or("Default", SkinTone::label);
            Ok(ActionOutcome {
                close_launcher: false,
                toast: Some(match &copy_rendered {
                    Some(glyph) => format!("Skin tone: {label} · copied {glyph}"),
                    None => format!("Skin tone set to {label}"),
                }),
                copy_text: copy_rendered,
                open_url: None,
                replace_query: None,
                refresh_results: true,
            })
        }
        _ => Err(format!("unsupported action `{action_id}`")),
    }
}

impl SparkGuestPlugin for EmojiPlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "emoji".into(),
            name: "Emoji".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Search, paste, and copy Unicode emoji and symbols".into(),
            default_trigger: "em".into(),
            icon_key: "sparkle".into(),
            accent_hex: "#F59E0B".into(),
            placeholder: "Search emoji, e.g. rocket, wave tone:medium, or 火箭".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(EmojiPlugin);
