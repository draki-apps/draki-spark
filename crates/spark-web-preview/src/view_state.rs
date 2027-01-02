use super::{BreadcrumbDisplay, DisplayRow, FooterChipDisplay, PluginDisplay, State};
use crate::engine::{FooterChip, PluginToggle};
use crate::virtual_fs::BreadcrumbPart;

impl State {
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
                "Search apps, files, 100 km to mi, #2b8cff, hash spark, or `sys `...".to_string();
        }

        self.raw_items = items;
        if self.raw_items.is_empty() {
            self.selected_idx = 0;
        } else if self.selected_idx >= self.raw_items.len() {
            self.selected_idx = self.raw_items.len() - 1;
        }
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
                "Try `100 km to mi`, `#2b8cff`, `hash spark`, `~/projects/spark/`, `tab `, `sys `, or `wx`."
                    .to_string();
            self.preview_swatch.clear();
        }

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
                let mut chars = item.payload.chars();
                let head: String = chars.by_ref().take(48).collect();
                let preview = if chars.next().is_some() {
                    format!("{head}...")
                } else {
                    item.payload.clone()
                };
                self.toast = format!("Copied: {preview}");
            }
            "update_dep" | "docker_toggle" | "k8s_ctx" | "kill_port" | "zip_compress" => {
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
