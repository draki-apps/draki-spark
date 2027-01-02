use super::PreviewEngine;
use super::controls::on_off;
use crate::virtual_fs::VirtualEntry;

impl PreviewEngine {
    pub fn apply_control(&mut self, key: &str, value: Option<&str>) -> String {
        match key {
            "dark_mode" => {
                self.controls.dark_mode = !self.controls.dark_mode;
                format!(
                    "Appearance switched to {}",
                    if self.controls.dark_mode {
                        "Dark Mode"
                    } else {
                        "Light Mode"
                    }
                )
            }
            "wifi" => {
                self.controls.wifi = !self.controls.wifi;
                format!("Wi-Fi {}", on_off(self.controls.wifi))
            }
            "muted" => {
                self.controls.muted = !self.controls.muted;
                format!(
                    "Audio {}",
                    if self.controls.muted {
                        "Muted"
                    } else {
                        "Unmuted"
                    }
                )
            }
            "volume" => {
                let next = match value {
                    Some("0%") => 0,
                    Some("50%") => 50,
                    Some("100%") => 100,
                    _ => match self.controls.volume {
                        0 => 50,
                        50 => 100,
                        _ => 0,
                    },
                };
                self.controls.volume = next;
                self.controls.muted = next == 0;
                format!("Output Volume set to {next}%")
            }
            "dock_autohide" => {
                self.controls.dock_autohide = !self.controls.dock_autohide;
                format!("Dock Auto-Hide {}", on_off(self.controls.dock_autohide))
            }
            "dock_position" => {
                let next = match value {
                    Some(v @ ("Left" | "Bottom" | "Right")) => v.to_string(),
                    _ => match self.controls.dock_position.as_str() {
                        "Left" => "Bottom".to_string(),
                        "Bottom" => "Right".to_string(),
                        _ => "Left".to_string(),
                    },
                };
                self.controls.dock_position = next.clone();
                format!("Dock Position set to {next}")
            }
            "hidden_files" => {
                self.controls.show_hidden_files = !self.controls.show_hidden_files;
                format!(
                    "Finder Hidden Files {}",
                    on_off(self.controls.show_hidden_files)
                )
            }
            "extensions" => {
                self.controls.show_extensions = !self.controls.show_extensions;
                format!("File Extensions {}", on_off(self.controls.show_extensions))
            }
            "desktop_icons" => {
                self.controls.desktop_icons = !self.controls.desktop_icons;
                format!("Desktop Icons {}", on_off(self.controls.desktop_icons))
            }
            "keep_awake" => {
                self.controls.keep_awake = !self.controls.keep_awake;
                format!(
                    "Keep Awake (caffeinate) {}",
                    on_off(self.controls.keep_awake)
                )
            }
            "vim_mode" => {
                self.controls.vim_mode = !self.controls.vim_mode;
                format!("Vim / Leap Mode {}", on_off(self.controls.vim_mode))
            }
            _ => "Control updated".to_string(),
        }
    }

    pub fn execute_custom(&mut self, action: &str, payload: &str) -> String {
        match action {
            "create_note" => self.create_quick_note(payload),
            "set_ai_model" => {
                self.active_ai_model = payload.to_string();
                format!("Default Quick AI model set to {payload}")
            }
            "launch_app" => {
                let (id, title) = payload.split_once('|').unwrap_or((payload, payload));
                let count = self
                    .launch_counts
                    .entry(id.to_string())
                    .and_modify(|c| *c = c.saturating_add(1))
                    .or_insert(1);
                if *count >= 2 {
                    format!("Launched {title} (SQLite frecency latched {count}x)")
                } else {
                    format!("Launched {title} (frecency recorded)")
                }
            }
            "update_dep" => {
                self.updated_deps.insert(payload.to_string());
                format!("Updated {payload} in ~/projects/spark/Cargo.toml")
            }
            "docker_toggle" => {
                if self.stopped_containers.contains(payload) {
                    self.stopped_containers.remove(payload);
                    format!("Started container {payload}")
                } else {
                    self.stopped_containers.insert(payload.to_string());
                    format!("Stopped container {payload}")
                }
            }
            "k8s_ctx" => {
                self.active_k8s_ctx = payload.to_string();
                format!("Switched kubectl context to {payload}")
            }
            "kill_port" => {
                if let Ok(port) = payload.parse::<u16>() {
                    self.freed_ports.insert(port);
                    return format!("Freed TCP :{port} via SIGTERM");
                }
                format!("Freed {payload}")
            }
            "zip_compress" => {
                let archive_path = "~/projects/spark/Cargo.toml.zip".to_string();
                if !self.entries.iter().any(|e| e.path == archive_path) {
                    self.entries.push(VirtualEntry {
                        path: archive_path.clone(),
                        parent: "~/projects/spark".to_string(),
                        name: "Cargo.toml.zip".to_string(),
                        is_dir: false,
                        size_label: "1.9 KB".to_string(),
                        kind_label: "ZIP Archive · Created".to_string(),
                        icon_key: "archive".to_string(),
                        preview_title: "Cargo.toml.zip".to_string(),
                        preview_subtitle: "Encrypted ZIP Archive · 1.9 KB".to_string(),
                        preview_body:
                            "Created in ~/projects/spark/Cargo.toml.zip\n\n  [file] Cargo.toml  4.1 KB -> 1.9 KB (54% saved)"
                                .to_string(),
                    });
                }
                format!("Compressed to {archive_path}")
            }
            _ => format!("Executed: {payload}"),
        }
    }
}
