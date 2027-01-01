use draki_contract::{draki_actions, draki_model};

use crate::engine::{FooterChip, PluginToggle, PreviewEngine, PreviewItem};
use crate::virtual_fs::BreadcrumbPart;

#[derive(Debug, Clone, Default)]
pub struct DisplayRow {
    pub id: String,
    pub index_label: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub icon_key: String,
    pub swatch_hex: String,
    pub control_kind: String,
    pub control_key: String,
    pub control_on: bool,
    pub control_value: String,
    pub choice_a: String,
    pub choice_b: String,
    pub choice_c: String,
    pub choice_a_payload: String,
    pub choice_b_payload: String,
    pub choice_c_payload: String,
    pub is_selected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BreadcrumbDisplay {
    pub label: String,
    pub target_query: String,
}

#[derive(Debug, Clone, Default)]
pub struct FooterChipDisplay {
    pub slot: String,
    pub key: String,
    pub vim_key: String,
    pub label: String,
    pub action: String,
    pub payload: String,
}

#[derive(Debug, Clone, Default)]
pub struct PluginDisplay {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub category: String,
    pub description: String,
    pub enabled: bool,
}

#[draki_model]
#[derive(Debug, Clone)]
pub struct State {
    pub query: String,
    pub context_app: String,
    pub trigger_key: String,
    pub trigger_label: String,
    pub placeholder: String,
    pub selected_idx: usize,
    pub items: Vec<DisplayRow>,
    pub breadcrumbs: Vec<BreadcrumbDisplay>,
    pub footer_chips: Vec<FooterChipDisplay>,
    pub plugins: Vec<PluginDisplay>,
    pub preview_title: String,
    pub preview_subtitle: String,
    pub preview_body: String,
    pub preview_swatch: String,
    pub result_count_label: String,
    pub toast: String,
    pub dark_mode: bool,
    pub vim_mode: bool,
    pub vim_normal: bool,
    pub show_settings: bool,
    pub settings_tab: String,
    engine: PreviewEngine,
    raw_items: Vec<PreviewItem>,
}

impl Default for State {
    fn default() -> Self {
        let mut s = Self {
            query: String::new(),
            context_app: "finder".to_string(),
            trigger_key: String::new(),
            trigger_label: String::new(),
            placeholder: "Search apps, files, math, colors, hashes, or type `sys `...".to_string(),
            selected_idx: 0,
            items: Vec::new(),
            breadcrumbs: Vec::new(),
            footer_chips: Vec::new(),
            plugins: Vec::new(),
            preview_title: String::new(),
            preview_subtitle: String::new(),
            preview_body: String::new(),
            preview_swatch: String::new(),
            result_count_label: String::new(),
            toast: "Live GPUI 0.3 WebAssembly · Type or click any preset".to_string(),
            dark_mode: true,
            vim_mode: true,
            vim_normal: false,
            show_settings: false,
            settings_tab: "general".to_string(),
            engine: PreviewEngine::new(),
            raw_items: Vec::new(),
        };
        s.refresh();
        s
    }
}

impl State {
    fn refresh(&mut self) {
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

    fn sync_view_rows(&mut self) {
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

    fn sync_plugins(&mut self) {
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

    fn activate_item(&mut self, idx: usize) {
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
                let preview = if item.payload.len() > 48 {
                    format!("{}...", &item.payload[..48])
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

#[draki_actions]
impl State {
    pub fn set_query(&mut self, value: String) {
        if self.vim_normal {
            return;
        }
        self.query = value;
        self.selected_idx = 0;
        self.refresh();
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
        self.selected_idx = 0;
        self.vim_normal = false;
        self.refresh();
    }

    pub fn run_preset(&mut self, preset: String) {
        self.show_settings = false;
        self.vim_normal = false;
        self.query = preset;
        self.selected_idx = 0;
        self.refresh();
    }

    pub fn set_context(&mut self, app: String) {
        self.show_settings = false;
        self.context_app = app.clone();
        self.query.clear();
        self.selected_idx = 0;
        let label = match app.as_str() {
            "browser" => "Browser (Active Tab: github.com/draki-apps/spark)",
            "terminal" => "Terminal (cwd: ~/projects/spark)",
            "editor" => "VS Code (Workspace: draki-spark)",
            _ => "Finder (Selected: ~/projects/spark/Cargo.toml)",
        };
        self.toast = format!("Context -> {label}");
        self.refresh();
    }

    pub fn select_by_id(&mut self, id: String) {
        if let Some(pos) = self.raw_items.iter().position(|item| item.id == id) {
            if self.selected_idx == pos {
                self.activate_item(pos);
            } else {
                self.selected_idx = pos;
                self.sync_view_rows();
            }
        }
    }

    pub fn move_down(&mut self) {
        if !self.raw_items.is_empty() && self.selected_idx + 1 < self.raw_items.len() {
            self.selected_idx += 1;
            self.sync_view_rows();
        }
    }

    pub fn move_up(&mut self) {
        if self.selected_idx > 0 {
            self.selected_idx -= 1;
            self.sync_view_rows();
        }
    }

    pub fn confirm_selected(&mut self) {
        self.activate_item(self.selected_idx);
    }

    pub fn open_breadcrumb(&mut self, target_query: String) {
        self.query = target_query;
        self.selected_idx = 0;
        self.vim_normal = false;
        self.refresh();
    }

    pub fn run_footer_slot(&mut self, slot: String) {
        let idx = slot.parse::<usize>().unwrap_or(0);
        let Some(chip) = self.footer_chips.get(idx).cloned() else {
            return;
        };
        match chip.action.as_str() {
            "preset" | "complete" => {
                self.query = chip.payload;
                self.selected_idx = 0;
                self.vim_normal = false;
                self.refresh();
            }
            "copy" => {
                self.toast = format!("Copied: {}", chip.payload);
            }
            _ => {
                self.toast = chip.payload;
            }
        }
    }

    pub fn toggle_control(&mut self, control_key: String) {
        self.toast = self.engine.apply_control(&control_key, None);
        self.dark_mode = self.engine.controls.dark_mode;
        self.vim_mode = self.engine.controls.vim_mode;
        self.refresh();
    }

    pub fn choose_control(&mut self, encoded: String) {
        if let Some((key, val)) = encoded.split_once('|') {
            self.toast = self.engine.apply_control(key, Some(val));
            self.dark_mode = self.engine.controls.dark_mode;
            self.vim_mode = self.engine.controls.vim_mode;
            self.refresh();
        }
    }

    pub fn toggle_theme(&mut self) {
        self.dark_mode = !self.dark_mode;
        self.engine.controls.dark_mode = self.dark_mode;
        self.toast = if self.dark_mode {
            "Switched live GPUI canvas to Dark Mode".to_string()
        } else {
            "Switched live GPUI canvas to Light Mode".to_string()
        };
        self.refresh();
    }

    pub fn toggle_settings(&mut self) {
        self.show_settings = !self.show_settings;
        if self.show_settings {
            self.vim_normal = false;
        }
    }

    pub fn set_settings_tab(&mut self, tab: String) {
        self.settings_tab = tab;
    }

    pub fn toggle_plugin(&mut self, plugin_id: String) {
        let enabled = self.engine.toggle_plugin(&plugin_id);
        self.toast = format!(
            "Plugin `{plugin_id}` {}",
            if enabled { "enabled" } else { "disabled" }
        );
        self.refresh();
    }

    pub fn toggle_vim_mode(&mut self) {
        self.vim_mode = !self.vim_mode;
        self.engine.controls.vim_mode = self.vim_mode;
        if !self.vim_mode {
            self.vim_normal = false;
        }
        self.toast = format!(
            "Vim / Leap Mode {}",
            if self.vim_mode { "ON" } else { "OFF" }
        );
        self.refresh();
    }

    pub fn enter_normal(&mut self) {
        if self.show_settings {
            self.show_settings = false;
            return;
        }
        if self.vim_mode && !self.vim_normal {
            self.vim_normal = true;
            self.toast =
                "Vim NORMAL · Press 1-9 to leap, A-G for footer actions, i to type".to_string();
        } else if self.vim_normal {
            self.vim_normal = false;
            self.query.clear();
            self.selected_idx = 0;
            self.refresh();
        }
    }

    pub fn enter_insert(&mut self) {
        self.vim_normal = false;
        self.toast = "Vim INSERT · Typing enabled".to_string();
    }

    pub fn leap_row(&mut self, num: String) {
        if !self.vim_normal {
            return;
        }
        if let Ok(n) = num.parse::<usize>()
            && n >= 1
            && n <= self.raw_items.len()
        {
            self.selected_idx = n - 1;
            self.sync_view_rows();
        }
    }

    pub fn vim_footer_letter(&mut self, slot: String) {
        if !self.vim_normal {
            return;
        }
        self.run_footer_slot(slot);
    }

    pub fn vim_space(&mut self) {
        if !self.vim_normal {
            return;
        }
        if let Some(item) = self.raw_items.get(self.selected_idx).cloned()
            && !item.control_kind.is_empty()
        {
            self.toggle_control(item.control_key);
        }
    }
}
