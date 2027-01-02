use super::{PreviewEngine, PreviewItem};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickNote {
    pub slug: String,
    pub title: String,
    pub tags: Vec<String>,
    pub updated_label: String,
    pub sync_label: String,
    pub body: String,
}

pub fn initial_notes() -> Vec<QuickNote> {
    vec![
        QuickNote {
            slug: "ship-v0-4".to_string(),
            title: "Ship Spark v0.4 Showcase Checklist".to_string(),
            tags: vec!["#work".to_string(), "#release".to_string()],
            updated_label: "Just now".to_string(),
            sync_label: "WebDAV HTTPS · Keychain".to_string(),
            body: "---\ntitle: Ship Spark v0.4 Showcase Checklist\ntags: [work, release]\nsync: WebDAV HTTPS · OS Keychain · ETag verified\n---\n\n- [x] Stacked Context Switcher (`Tab ⇄` sibling deck)\n- [x] Quick Notes (`note`, `note #work`, `note ship v0.4`)\n- [x] Quick AI (`gpt summarize`, `gpt fix`, Local Ollama + BYOK)\n- [x] WCAG 2.1 Color Contrast (`#1e293b vs #ffffff`)\n- [ ] Tag 3-OS release installers & `.blockmap` manifests".to_string(),
        },
        QuickNote {
            slug: "gpui-3os-parity".to_string(),
            title: "3-OS Native GPUI Parity Matrix".to_string(),
            tags: vec!["#work".to_string(), "#arch".to_string()],
            updated_label: "14m ago".to_string(),
            sync_label: "WebDAV HTTPS · Keychain".to_string(),
            body: "---\ntitle: 3-OS Native GPUI Parity Matrix\ntags: [work, arch]\n---\n\n- macOS: Metal + Quick Look + Touch ID Keychain + Apple Vision OCR\n- Windows: DirectX/Vulkan + DWM tiling + Win32 Credential Mgr + WinRT OCR\n- Linux GNOME: Wayland/X11 Vulkan + Secret Service + Portal PickColor/OCR\n- i18n: External `locales/en.json` & `locales/zh-CN.json` catalogs".to_string(),
        },
        QuickNote {
            slug: "quick-ai-prompts".to_string(),
            title: "Quick AI Local Ollama & BYOK Routing".to_string(),
            tags: vec!["#ai".to_string(), "#idea".to_string()],
            updated_label: "1h ago".to_string(),
            sync_label: "WebDAV HTTPS · Conflict-Safe".to_string(),
            body: "---\ntitle: Quick AI Local Ollama & BYOK Routing\ntags: [ai, idea]\n---\n\nUse `gpt @ollama summarize` for air-gapped code reviews on local Ollama (`qwen2.5-coder:7b` @ `127.0.0.1:11434`), and `gpt fix` with Keychain-stored BYOK keys for instant clipboard rewrites.".to_string(),
        },
        QuickNote {
            slug: "reading-scratchpad".to_string(),
            title: "Weekend Rust & WASM Reading Scratchpad".to_string(),
            tags: vec!["#personal".to_string()],
            updated_label: "Yesterday".to_string(),
            sync_label: "Local Markdown".to_string(),
            body: "---\ntitle: Weekend Rust & WASM Reading Scratchpad\ntags: [personal]\n---\n\n- Wasmtime component model epoch interruption budgets\n- SQLite WAL 14-day exponential frecency + 2-launch latches\n- Conflict-safe `.conflict-<device>-<ts>.md` WebDAV merges".to_string(),
        },
    ]
}

fn extract_tags_and_terms(raw: &str) -> (Vec<String>, String) {
    let mut tags = Vec::new();
    let mut words = Vec::new();
    for token in raw.split_whitespace() {
        if token.starts_with('#') && token.chars().count() > 1 {
            tags.push(token.to_lowercase());
        } else {
            words.push(token);
        }
    }
    (tags, words.join(" "))
}

pub(super) fn slugify_note(text: &str, fallback_idx: usize) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 28 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("memo-{fallback_idx}")
    } else {
        trimmed.to_string()
    }
}

impl PreviewEngine {
    pub(super) fn query_notes(&self, body: &str) -> Vec<PreviewItem> {
        let trimmed = body.trim();
        let (wanted_tags, free_text) = extract_tags_and_terms(trimmed);
        let free_lower = free_text.to_lowercase();
        let mut out = Vec::new();

        if !free_text.is_empty() {
            let capture_tags = if wanted_tags.is_empty() {
                vec!["#scratchpad".to_string()]
            } else {
                wanted_tags.clone()
            };
            let tags_joined = capture_tags.join(" ");
            let slug = slugify_note(&free_text, self.notes.len() + 1);
            let draft_md = format!(
                "---\ntitle: {free_text}\ntags: [{}]\nsync: WebDAV HTTPS (OS Keychain · conflict-safe)\n---\n\n{free_text}\n",
                capture_tags
                    .iter()
                    .map(|t| t.trim_start_matches('#'))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            out.push(PreviewItem {
                id: "note:create".to_string(),
                title: format!("Capture Quick Note · \"{free_text}\""),
                subtitle: format!("{tags_joined} · Press Enter to save to notes/{slug}.md"),
                badge: "New Note".to_string(),
                icon_key: "note".to_string(),
                swatch_hex: String::new(),
                primary_action: "create_note".to_string(),
                payload: trimmed.to_string(),
                copy_text: draft_md.clone(),
                preview_title: format!("Scratchpad Draft · {slug}.md"),
                preview_subtitle: format!("{tags_joined} · Conflict-Safe WebDAV Markdown"),
                preview_body: draft_md,
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_920,
            });
        }

        for (idx, note) in self.notes.iter().enumerate() {
            let tags_match = wanted_tags.iter().all(|wanted| {
                note.tags
                    .iter()
                    .any(|existing| existing.to_lowercase().starts_with(wanted))
            });
            if !tags_match {
                continue;
            }
            let text_match = free_lower.is_empty()
                || note.title.to_lowercase().contains(&free_lower)
                || note.body.to_lowercase().contains(&free_lower)
                || note
                    .tags
                    .iter()
                    .any(|t| t.to_lowercase().contains(&free_lower));
            if !text_match {
                continue;
            }
            let tag_str = note.tags.join(" ");
            out.push(PreviewItem {
                id: format!("note:item:{}", note.slug),
                title: note.title.clone(),
                subtitle: format!("{tag_str} · {} · {}", note.updated_label, note.sync_label),
                badge: note
                    .tags
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "Note".to_string()),
                icon_key: "note".to_string(),
                swatch_hex: String::new(),
                primary_action: "copy".to_string(),
                payload: note.body.clone(),
                copy_text: note.body.clone(),
                preview_title: format!("{}.md", note.slug),
                preview_subtitle: format!("{tag_str} · {}", note.sync_label),
                preview_body: note.body.clone(),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_600 - (idx as i64 * 20),
            });
        }

        if trimmed.is_empty() {
            for (idx, (tag, desc)) in [
                ("#work", "Filter engineering & release notes"),
                ("#release", "Filter v0.4 release checklists"),
                ("#ai", "Filter Quick AI & Ollama prompt notes"),
            ]
            .into_iter()
            .enumerate()
            {
                out.push(PreviewItem {
                    id: format!("note:tag:{tag}"),
                    title: format!("Filter by {tag}"),
                    subtitle: format!("{desc} · Press Enter or Tab ⇄"),
                    badge: "Tag Filter".to_string(),
                    icon_key: "note".to_string(),
                    swatch_hex: String::new(),
                    primary_action: "complete".to_string(),
                    payload: format!("note {tag}"),
                    copy_text: tag.to_string(),
                    preview_title: format!("Tag Filter · {tag}"),
                    preview_subtitle: "Quick Notes `#tag` query".to_string(),
                    preview_body: format!(
                        "Query: `note {tag}`\n\nFilters local Markdown notes tagged `{tag}` with 0ms in-memory indexing and HTTPS WebDAV sync."
                    ),
                    preview_path: String::new(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: 8_800 - (idx as i64 * 15),
                });
            }
        }

        out
    }

    pub(super) fn create_quick_note(&mut self, raw_payload: &str) -> String {
        let (mut tags, free_text) = extract_tags_and_terms(raw_payload.trim());
        let title = if free_text.is_empty() {
            "Quick Scratchpad Memo".to_string()
        } else {
            free_text
        };
        if tags.is_empty() {
            tags.push("#scratchpad".to_string());
        }
        let slug = slugify_note(&title, self.notes.len() + 1);
        let tag_names = tags
            .iter()
            .map(|t| t.trim_start_matches('#'))
            .collect::<Vec<_>>()
            .join(", ");
        let body = format!(
            "---\ntitle: {title}\ntags: [{tag_names}]\nsync: WebDAV HTTPS · Conflict-Safe\n---\n\n{title}"
        );
        self.notes.insert(
            0,
            QuickNote {
                slug: slug.clone(),
                title: title.clone(),
                tags,
                updated_label: "Just now".to_string(),
                sync_label: "Saved · WebDAV Ready".to_string(),
                body,
            },
        );
        format!("Saved note notes/{slug}.md")
    }
}
