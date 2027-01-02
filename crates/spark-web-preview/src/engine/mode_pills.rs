use super::PreviewEngine;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModePillInfo {
    pub id: String,
    pub label: String,
    pub target_query: String,
    pub active: bool,
}

impl PreviewEngine {
    pub fn mode_pills_for(&self, raw_query: &str, trigger_key: &str) -> Vec<ModePillInfo> {
        let trimmed = raw_query.trim();

        // 1. Quick Notes `#tag` deck switcher
        if matches!(trigger_key, "note" | "notes" | "memo") {
            let lower = trimmed.to_ascii_lowercase();
            let active_id = if lower.contains("#work") {
                "note-work"
            } else if lower.contains("#release") {
                "note-release"
            } else if lower.contains("#ai") {
                "note-ai"
            } else {
                "note-all"
            };
            return build_ring(
                &[
                    ("note-all", "All Notes", "note "),
                    ("note-work", "#work", "note #work"),
                    ("note-release", "#release", "note #release"),
                    ("note-ai", "#ai", "note #ai"),
                ],
                active_id,
            );
        }

        // 2. Quick AI action & local-inference deck switcher
        if matches!(trigger_key, "gpt" | "ai") {
            let lower = trimmed.to_ascii_lowercase();
            let active_id = if lower.contains("@ollama") {
                "ai-ollama"
            } else if lower.contains(" gpt fix")
                || lower.ends_with(" fix")
                || lower.contains(" fix ")
            {
                "ai-fix"
            } else if lower.contains("summarize") {
                "ai-sum"
            } else {
                "ai-overview"
            };
            return build_ring(
                &[
                    ("ai-overview", "Quick AI", "gpt "),
                    ("ai-sum", "Summarize", "gpt summarize"),
                    ("ai-fix", "Fix & Patch", "gpt fix"),
                    ("ai-ollama", "Local Ollama", "gpt @ollama summarize"),
                ],
                active_id,
            );
        }

        // 3. Directory & workspace tool ring (Files <-> Live Grep <-> Crates <-> Archive)
        if matches!(trigger_key, "files" | "rg" | "crate" | "zip") {
            let active_id = trigger_key;
            let specs = [
                ("files", "Files", "~/projects/spark/"),
                ("rg", "Live Grep", "rg "),
                ("crate", "Crates", "crate "),
                ("zip", "Archive", "zip "),
            ];
            return build_ring(&specs, active_id);
        }

        // 4. Browser tool ring (2FA Vault <-> Clean URL <-> QR Code <-> Live Tabs)
        if matches!(trigger_key, "otp" | "clip" | "qr" | "tab") {
            let specs = [
                ("otp", "2FA Vault", "otp "),
                ("clip", "Clean URL", "clip "),
                ("qr", "QR Code", "qr "),
                ("tab", "Live Tabs", "tab "),
            ];
            return build_ring(&specs, trigger_key);
        }

        // 5. DevOps / Terminal tool ring (Ports <-> Docker <-> Kubernetes <-> SSH)
        if matches!(trigger_key, "port" | "dk" | "k8s" | "ssh") {
            let specs = [
                ("port", "Ports", "port "),
                ("dk", "Docker", "dk "),
                ("k8s", "Kubernetes", "k8s "),
                ("ssh", "SSH", "ssh "),
            ];
            return build_ring(&specs, trigger_key);
        }

        // 6. Empty-query foreground Context Switcher rings
        if trimmed.is_empty() {
            return match self.context_app.as_str() {
                "browser" => build_ring(
                    &[
                        ("ctx", "Site Context", ""),
                        ("otp", "2FA Vault", "otp "),
                        ("clip", "Clean URL", "clip "),
                        ("qr", "QR Code", "qr "),
                    ],
                    "ctx",
                ),
                "terminal" => build_ring(
                    &[
                        ("ctx", "cwd Context", ""),
                        ("port", "Ports", "port "),
                        ("dk", "Docker", "dk "),
                        ("rg", "Live Grep", "rg "),
                    ],
                    "ctx",
                ),
                "editor" => build_ring(
                    &[
                        ("ctx", "Workspace", ""),
                        ("crate", "Cargo.toml", "crate "),
                        ("rg", "Live Grep", "rg "),
                        ("note", "Quick Notes", "note #work"),
                    ],
                    "ctx",
                ),
                _ => build_ring(
                    &[
                        ("ctx", "Selection", ""),
                        ("files", "Files", "~/projects/spark/"),
                        ("rg", "Live Grep", "rg "),
                        ("crate", "Crates", "crate "),
                    ],
                    "ctx",
                ),
            };
        }

        Vec::new()
    }
}

fn build_ring(specs: &[(&str, &str, &str)], active_id: &str) -> Vec<ModePillInfo> {
    specs
        .iter()
        .map(|&(id, label, target)| ModePillInfo {
            id: id.to_string(),
            label: label.to_string(),
            target_query: target.to_string(),
            active: id == active_id,
        })
        .collect()
}
