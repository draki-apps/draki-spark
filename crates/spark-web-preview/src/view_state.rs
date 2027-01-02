use super::{
    BreadcrumbDisplay, DisplayRow, FooterChipDisplay, ModePillDisplay, PluginDisplay, State,
};
use crate::engine::{
    FooterChip, HistoryNavigator, ModePillInfo, PluginToggle, PreviewEngine, truncate_chars,
};
use crate::virtual_fs::BreadcrumbPart;

impl State {
    pub(super) fn new_default() -> Self {
        let engine = PreviewEngine::new();
        let first_note_id = engine
            .notes
            .first()
            .map(|n| n.id.clone())
            .unwrap_or_else(|| "note-1".to_string());
        let mut s = Self {
            query: String::new(),
            context_app: "finder".to_string(),
            trigger_key: String::new(),
            trigger_label: String::new(),
            placeholder:
                "Search apps, note #work, gpt summarize, = 128 * 4, #1e293b vs #ffffff..."
                    .to_string(),
            selected_idx: 0,
            items: Vec::new(),
            breadcrumbs: Vec::new(),
            mode_pills: Vec::new(),
            has_mode_pills: false,
            has_three_mode_pills: false,
            mode_count_label: String::new(),
            footer_chips: Vec::new(),
            plugins: Vec::new(),
            preview_title: String::new(),
            preview_subtitle: String::new(),
            preview_body: String::new(),
            preview_swatch: String::new(),
            result_count_label: String::new(),
            toast: "Live GPUI 0.3 WASM · Type for Ctrl+E ghost, Alt+Up/Down history, Ctrl+R search"
                .to_string(),
            dark_mode: true,
            selected_is_dark_control: false,
            vim_mode: true,
            vim_normal: false,
            show_settings: false,
            settings_tab: "general".to_string(),
            ghost_suffix: String::new(),
            ghost_full_query: String::new(),
            has_ghost: false,
            history_cycling: false,
            history_pos_label: String::new(),
            show_history_search: false,
            history_search_query: String::new(),
            history_restore_query: String::new(),
            history_selected_idx: 0,
            history_hits: Vec::new(),
            history_count_label: String::new(),
            history_preview_query: String::new(),
            history_preview_meta: String::new(),
            history_preview_summary: String::new(),
            preview_note_id: String::new(),
            preview_note_pinned: false,
            preview_note_tasks_label: String::new(),
            preview_note_blocks: Vec::new(),
            show_notes_drawer: false,
            notes_filter_query: String::new(),
            notes_active_tag: String::new(),
            notes_view_mode: "preview".to_string(),
            notes_quick_input: String::new(),
            active_note_id: first_note_id,
            active_note_slug: String::new(),
            active_note_title: String::new(),
            active_note_tags_label: String::new(),
            active_note_updated: String::new(),
            active_note_pinned: false,
            active_note_raw: String::new(),
            active_note_blocks: Vec::new(),
            active_note_words_label: String::new(),
            active_note_tasks_label: String::new(),
            note_tag_chips: Vec::new(),
            pinned_notes: Vec::new(),
            recent_notes: Vec::new(),
            notes_total_label: String::new(),
            webdav_status: "synced".to_string(),
            webdav_label: String::new(),
            engine,
            raw_items: Vec::new(),
            history_nav: HistoryNavigator::default(),
        };
        s.refresh();
        s
    }

    pub(super) fn refresh(&mut self) {
        self.engine.context_app = self.context_app.clone();
        self.engine.controls.dark_mode = self.dark_mode;
        self.engine.controls.vim_mode = self.vim_mode;

        let (trigger, items) = self.engine.search(&self.query);
        if let Some(t) = trigger {
            self.trigger_key = t.key;
            self.trigger_label = t.label;
            self.placeholder = t.placeholder;
        } else {
            self.trigger_key.clear();
            self.trigger_label.clear();
            self.placeholder =
                "Search apps, note #work, gpt summarize, = 128 * 4, #1e293b vs #ffffff..."
                    .to_string();
        }

        let pills: Vec<ModePillInfo> = self.engine.mode_pills_for(&self.query, &self.trigger_key);
        self.has_mode_pills = pills.len() > 1;
        self.has_three_mode_pills = pills.len() > 2;
        self.mode_count_label = if self.has_mode_pills {
            format!("{} tools", pills.len())
        } else {
            String::new()
        };
        self.mode_pills = pills
            .into_iter()
            .map(|p| ModePillDisplay {
                id: p.id,
                label: p.label,
                target_query: p.target_query,
                active: p.active,
            })
            .collect();

        self.raw_items = items;
        if self.raw_items.is_empty() {
            self.selected_idx = 0;
        } else if self.selected_idx >= self.raw_items.len() {
            self.selected_idx = self.raw_items.len() - 1;
        }
        self.sync_ghost();
        self.sync_notes_drawer();
        self.sync_view_rows();
        self.sync_plugins();
    }

    pub(super) fn sync_view_rows(&mut self) {
        self.items = self
            .raw_items
            .iter()
            .enumerate()
            .map(|(idx, item)| DisplayRow {
                id: item.id.clone(),
                index_label: if idx < 9 {
                    (idx + 1).to_string()
                } else {
                    String::new()
                },
                title: item.title.clone(),
                subtitle: item.subtitle.clone(),
                badge: item.badge.clone(),
                icon_key: item.icon_key.clone(),
                swatch_hex: item.swatch_hex.clone(),
                control_kind: item.control_kind.clone(),
                control_key: item.control_key.clone(),
                control_on: item.control_on,
                control_value: item.control_value.clone(),
                choice_a: item.choice_a.clone(),
                choice_b: item.choice_b.clone(),
                choice_c: item.choice_c.clone(),
                choice_a_payload: format!("{}|{}", item.control_key, item.choice_a),
                choice_b_payload: format!("{}|{}", item.control_key, item.choice_b),
                choice_c_payload: format!("{}|{}", item.control_key, item.choice_c),
                is_pinned: item.id.starts_with("note:item:") && item.control_on,
                is_selected: idx == self.selected_idx,
            })
            .collect();

        let count = self.raw_items.len();
        self.result_count_label = if count == 1 {
            "1 result".to_string()
        } else {
            format!("{count} results")
        };

        let active = self.raw_items.get(self.selected_idx);
        self.selected_is_dark_control = active.is_some_and(|i| i.control_key == "dark_mode");
        if let Some(item) = active {
            self.preview_title = item.preview_title.clone();
            self.preview_subtitle = item.preview_subtitle.clone();
            self.preview_body = item.preview_body.clone();
            self.preview_swatch = item.swatch_hex.clone();
        } else {
            self.preview_title = "Spark Launcher".to_string();
            self.preview_subtitle = "No matching results".to_string();
            self.preview_body =
                "Try `note #work`, `gpt summarize`, `= 128 * 4`, `#1e293b vs #ffffff`, `~/projects/spark/`, `sys `, or `wx`."
                    .to_string();
            self.preview_swatch.clear();
        }
        let active_note_id = active.and_then(|i| {
            if let Some(id) = i.id.strip_prefix("note:item:") {
                Some(id.to_string())
            } else if matches!(i.id.as_str(), "plugin-entry:note" | "app:notes") {
                self.engine.notes.first().map(|n| n.id.clone())
            } else {
                None
            }
        });

        let crumbs: Vec<BreadcrumbPart> = self.engine.breadcrumbs_for_item(active);
        self.breadcrumbs = crumbs
            .into_iter()
            .map(|c| BreadcrumbDisplay {
                label: c.label,
                target_query: c.target_query,
            })
            .collect();

        let chips: Vec<FooterChip> = self.engine.footer_chips(active);
        self.footer_chips = chips
            .into_iter()
            .enumerate()
            .map(|(slot_idx, c)| FooterChipDisplay {
                slot: slot_idx.to_string(),
                key: c.key,
                vim_key: c.vim_key,
                label: c.label,
                action: c.action,
                payload: c.payload,
            })
            .collect();
        self.sync_preview_note(active_note_id.as_deref());
    }

    pub(super) fn sync_plugins(&mut self) {
        let list: Vec<PluginToggle> = self.engine.plugin_list();
        self.plugins = list
            .into_iter()
            .map(|p| PluginDisplay {
                id: p.id,
                name: p.name,
                trigger: p.trigger,
                category: p.category,
                description: p.description,
                enabled: p.enabled,
            })
            .collect();
    }

    pub(super) fn activate_item(&mut self, idx: usize) {
        let Some(item) = self.raw_items.get(idx).cloned() else {
            return;
        };
        if !self.query.trim().is_empty() {
            self.engine
                .history
                .record(&self.query, &self.trigger_label, &item.title);
        }
        self.reset_history_nav();
        match item.primary_action.as_str() {
            "complete" | "preset" | "open_dir" => {
                self.query = item.payload;
                self.selected_idx = 0;
                self.vim_normal = false;
                self.refresh();
            }
            "open_path" => {
                if item.icon_key == "folder" {
                    self.query = format!("{}/", item.payload.trim_end_matches('/'));
                    self.selected_idx = 0;
                    self.refresh();
                } else {
                    self.toast = format!("Previewing {}", item.payload);
                }
            }
            "control" => {
                self.toast = self.engine.apply_control(&item.control_key, None);
                self.dark_mode = self.engine.controls.dark_mode;
                self.vim_mode = self.engine.controls.vim_mode;
                self.refresh();
            }
            "copy" => {
                self.toast = format!("Copied: {}", truncate_chars(&item.payload, 48));
                self.sync_ghost();
            }
            "create_note" => {
                self.toast = self.engine.execute_custom("create_note", &item.payload);
                if let Some(first) = self.engine.notes.first() {
                    self.active_note_id = first.id.clone();
                }
                self.query = "note ".to_string();
                self.selected_idx = 0;
                self.refresh();
            }
            "set_ai_model" | "launch_app" | "update_dep" | "docker_toggle" | "k8s_ctx"
            | "kill_port" | "zip_compress" => {
                self.toast = self
                    .engine
                    .execute_custom(&item.primary_action, &item.payload);
                self.refresh();
            }
            _ => {
                self.toast = item.payload;
            }
        }
    }
}
