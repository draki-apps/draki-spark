use spark_plugin_guest::{ResultItem, action_exec, fuzzy_score};

pub(crate) struct Preset {
    pub id: &'static str,
    pub title: &'static str,
    pub title_zh: &'static str,
    pub subtitle: &'static str,
    pub aliases: &'static [&'static str],
    pub rank: i64,
}

const PRESETS: &[Preset] = &[
    Preset {
        id: "left-half",
        title: "Left Half",
        title_zh: "左半屏",
        subtitle: "Fill the left half of the visible screen",
        aliases: &["left", "left half", "左半屏"],
        rank: 1300,
    },
    Preset {
        id: "right-half",
        title: "Right Half",
        title_zh: "右半屏",
        subtitle: "Fill the right half of the visible screen",
        aliases: &["right", "right half", "右半屏"],
        rank: 1290,
    },
    Preset {
        id: "top-half",
        title: "Top Half",
        title_zh: "上半屏",
        subtitle: "Fill the top half of the visible screen",
        aliases: &["top", "top half", "上半屏"],
        rank: 1280,
    },
    Preset {
        id: "bottom-half",
        title: "Bottom Half",
        title_zh: "下半屏",
        subtitle: "Fill the bottom half of the visible screen",
        aliases: &["bottom", "bottom half", "下半屏"],
        rank: 1270,
    },
    Preset {
        id: "maximize",
        title: "Maximize",
        title_zh: "最大化",
        subtitle: "Fill the visible screen, leaving the menu bar and Dock",
        aliases: &["max", "fullscreen", "full screen", "最大化", "全屏"],
        rank: 1220,
    },
    Preset {
        id: "almost-maximize",
        title: "Almost Maximize",
        title_zh: "居中放大",
        subtitle: "Center the window at 85% of the visible screen",
        aliases: &["almost", "85%", "居中放大"],
        rank: 1210,
    },
    Preset {
        id: "center",
        title: "Center",
        title_zh: "居中",
        subtitle: "Keep the size and center it in the visible screen",
        aliases: &["centre", "middle", "居中"],
        rank: 1200,
    },
    Preset {
        id: "left-third",
        title: "Left Third",
        title_zh: "左三分之一",
        subtitle: "Fill the left third of the visible screen",
        aliases: &["left third", "左三分之一"],
        rank: 1195,
    },
    Preset {
        id: "center-third",
        title: "Center Third",
        title_zh: "中三分之一",
        subtitle: "Fill the center third of the visible screen",
        aliases: &["center third", "中三分之一"],
        rank: 1194,
    },
    Preset {
        id: "right-third",
        title: "Right Third",
        title_zh: "右三分之一",
        subtitle: "Fill the right third of the visible screen",
        aliases: &["right third", "右三分之一"],
        rank: 1193,
    },
    Preset {
        id: "next-display",
        title: "Next Display",
        title_zh: "下一块屏幕",
        subtitle: "Move to the next display, scaled to stay visible",
        aliases: &["next screen", "next monitor", "下一屏幕"],
        rank: 1190,
    },
    Preset {
        id: "prev-display",
        title: "Previous Display",
        title_zh: "上一块屏幕",
        subtitle: "Move to the previous display, scaled to stay visible",
        aliases: &["prev", "previous display", "previous screen", "上一屏幕"],
        rank: 1185,
    },
];

pub(crate) fn search(query: &str, triggered: bool, limit: u32) -> Vec<ResultItem> {
    let query = query.trim();
    if query.is_empty() {
        if !triggered {
            return Vec::new();
        }
        return limit_items(
            PRESETS
                .iter()
                .map(|preset| item(preset, preset.rank))
                .collect(),
            limit,
        );
    }
    let mut items = Vec::new();
    for preset in PRESETS {
        let fields = fields(preset);
        let Some(mut score) = fuzzy_score(query, &fields) else {
            continue;
        };
        if exact(query, preset) {
            score += 1_000_000;
        }
        items.push(item(preset, score));
    }
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
    });
    limit_items(items, limit)
}

pub(crate) fn resolve<'a>(action_id: &'a str, payload: &'a str) -> Option<&'static Preset> {
    find(action_id).or_else(|| find(payload))
}

pub(crate) fn toast(preset: &Preset) -> String {
    format!("Moved window to {}", preset.title)
}

fn find(raw: &str) -> Option<&'static Preset> {
    let key = raw.trim();
    if key.is_empty() {
        return None;
    }
    PRESETS.iter().find(|preset| {
        preset.id.eq_ignore_ascii_case(key)
            || preset.title.eq_ignore_ascii_case(key)
            || preset.title_zh == key
            || preset
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(key))
    })
}

fn fields(preset: &Preset) -> Vec<&str> {
    let mut fields = vec![preset.title, preset.title_zh, preset.subtitle, preset.id];
    fields.extend_from_slice(preset.aliases);
    fields
}

fn exact(query: &str, preset: &Preset) -> bool {
    preset.title.eq_ignore_ascii_case(query)
        || preset.title_zh == query
        || preset.id.eq_ignore_ascii_case(query)
        || preset
            .aliases
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(query))
}

fn item(preset: &Preset, score: i64) -> ResultItem {
    ResultItem {
        id: format!("window-manager:{}", preset.id),
        title: format!("{} / {}", preset.title, preset.title_zh),
        subtitle: preset.subtitle.into(),
        icon_key: "display".into(),
        badge: Some("Window".into()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: action_exec(preset.id, preset.title, preset.id),
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn limit_items(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    if limit > 0 {
        items.truncate(usize::try_from(limit).unwrap_or(items.len()));
    }
    items
}
