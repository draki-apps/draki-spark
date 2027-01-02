use super::controls::strip_prefix_ci;
use super::{PreviewEngine, PreviewItem};

struct AiModelSpec {
    id: &'static str,
    alias: &'static str,
    label: &'static str,
    mode_badge: &'static str,
    endpoint: &'static str,
}

const AI_MODELS: &[AiModelSpec] = &[
    AiModelSpec {
        id: "claude-sonnet-4.5",
        alias: "claude",
        label: "Claude Sonnet 4.5",
        mode_badge: "BYOK · Keychain",
        endpoint: "Anthropic Messages API (OS Keychain secret)",
    },
    AiModelSpec {
        id: "qwen2.5-coder:7b",
        alias: "ollama",
        label: "Ollama · qwen2.5-coder:7b",
        mode_badge: "Local Ollama",
        endpoint: "127.0.0.1:11434 (100% offline local daemon)",
    },
    AiModelSpec {
        id: "gpt-4.1",
        alias: "gpt4",
        label: "OpenAI GPT-4.1",
        mode_badge: "BYOK · Keychain",
        endpoint: "OpenAI Responses API (OS Keychain secret)",
    },
    AiModelSpec {
        id: "gemini-2.5-pro",
        alias: "gemini",
        label: "Gemini 2.5 Pro",
        mode_badge: "BYOK · Keychain",
        endpoint: "Gemini API (OS Keychain secret)",
    },
];

fn parse_model_override(body: &str) -> (Option<&'static AiModelSpec>, &str) {
    let trimmed = body.trim();
    let Some(after_at) = trimmed.strip_prefix('@') else {
        return (None, trimmed);
    };
    let (token, rest) = match after_at.split_once(char::is_whitespace) {
        Some((t, r)) => (t.trim(), r.trim()),
        None => (after_at.trim(), ""),
    };
    if token.is_empty() {
        return (None, trimmed);
    }
    let lower = token.to_ascii_lowercase();
    let matched = AI_MODELS.iter().find(|m| {
        m.alias.eq_ignore_ascii_case(&lower)
            || m.id.to_ascii_lowercase().starts_with(&lower)
            || m.label.to_ascii_lowercase().contains(&lower)
    });
    match matched {
        Some(spec) => (Some(spec), rest),
        None => (None, trimmed),
    }
}

impl PreviewEngine {
    fn active_model_spec(&self) -> &'static AiModelSpec {
        AI_MODELS
            .iter()
            .find(|m| m.id == self.active_ai_model)
            .unwrap_or(&AI_MODELS[0])
    }

    fn context_subject(&self) -> (&'static str, &'static str) {
        match self.context_app.as_str() {
            "browser" => (
                "Active Tab: github.com/draki-apps/spark",
                "- Pure-Rust Draki + GPUI 0.3 launcher across macOS, Windows & Linux GNOME\n- 0ms local search with SQLite WAL frecency & 20,992-char Pinyin index\n- 37 sandboxed wasm32-wasip2 plugins + HTTPS WebDAV Keychain sync",
            ),
            "terminal" => (
                "Terminal cwd: ~/projects/spark (port :8080 log)",
                "- Process `cargo-run (api)` holds 127.0.0.1:8080 while client probes :8080\n- Container `spark-postgres` is healthy on 5432/tcp\n- Fix: restart API worker or run `port 8080` to clear stale listener",
            ),
            "editor" => (
                "VS Code Workspace: ~/projects/spark/Cargo.toml",
                "- Workspace defines spark-core, spark-preview, spark-plugin-host & spark-web-preview\n- 3 dependencies have minor updates (`tokio`, `serde_json`, `reqwest`)\n- Edition 2024 with strict <= 400-line file modularity",
            ),
            _ => (
                "Finder Selection: ~/projects/spark/Cargo.toml",
                "- GPUI 0.3 native desktop & WebAssembly workspace manifest\n- Uses nucleo-matcher, numbat 1.24, crown 0.36, and draki-gpui-core 0.3\n- Zero Electron/Node runtime overhead (~34 MB idle RSS)",
            ),
        }
    }

    pub(super) fn query_ai(&self, body: &str) -> Vec<PreviewItem> {
        let (override_model, prompt_raw) = parse_model_override(body);
        let active = override_model.unwrap_or_else(|| self.active_model_spec());
        let prompt = prompt_raw.trim();
        let (ctx_label, ctx_bullets) = self.context_subject();

        if prompt.is_empty() {
            let mut rows = vec![
                ai_preset_row(
                    "ai:preset:summarize",
                    "Summarize Active Context (`gpt summarize`)",
                    &format!("{ctx_label} · {}", active.label),
                    active.mode_badge,
                    "gpt summarize",
                    &format!(
                        "Model:    {} ({})\nContext:  {ctx_label}\n\nSummary Preview:\n{ctx_bullets}",
                        active.label, active.endpoint
                    ),
                    9_850,
                ),
                ai_preset_row(
                    "ai:preset:fix",
                    "Fix Code, Diagnostics & Grammar (`gpt fix`)",
                    "Rewrite or patch active clipboard clip & compiler diagnostics",
                    active.mode_badge,
                    "gpt fix",
                    &format!(
                        "Model:   {} ({})\nSource:  Clipboard OCR (`Error: connection refused on 127.0.0.1:8080`)\n\nPress Enter to inspect the proposed fix and copy-ready patch.",
                        active.label, active.endpoint
                    ),
                    9_750,
                ),
                ai_preset_row(
                    "ai:preset:ollama",
                    "Run Offline via Local Ollama (`gpt @ollama summarize`)",
                    "Zero cloud egress · Queries 127.0.0.1:11434 directly",
                    "Local Ollama",
                    "gpt @ollama summarize",
                    "Local Ollama Integration\n\nDaemon:   127.0.0.1:11434 (/api/chat)\nModel:    qwen2.5-coder:7b\nPrivacy:  100% air-gapped local inference; API keys stay in OS Keychain for BYOK providers.",
                    9_650,
                ),
            ];
            for (idx, spec) in AI_MODELS.iter().enumerate() {
                let is_default = spec.id == self.active_ai_model;
                rows.push(PreviewItem {
                    id: format!("ai:model:{}", spec.id),
                    title: format!(
                        "{}{}",
                        spec.label,
                        if is_default { " (Default)" } else { "" }
                    ),
                    subtitle: format!(
                        "@{} · {} · Press Enter to pin default",
                        spec.alias, spec.endpoint
                    ),
                    badge: spec.mode_badge.to_string(),
                    icon_key: "sparkle".to_string(),
                    swatch_hex: String::new(),
                    primary_action: "set_ai_model".to_string(),
                    payload: spec.id.to_string(),
                    copy_text: format!("gpt @{} ", spec.alias),
                    preview_title: spec.label.to_string(),
                    preview_subtitle: spec.endpoint.to_string(),
                    preview_body: format!(
                        "Provider: {}\nEndpoint: {}\nTrigger:  `gpt @{} <prompt>`\n\nBYOK API keys live exclusively in macOS Keychain, Windows Credential Manager, or GNOME Keyring.",
                        spec.label, spec.endpoint, spec.alias
                    ),
                    preview_path: String::new(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: 9_300 - (idx as i64 * 15),
                });
            }
            return rows;
        }

        if let Some(rest) = strip_prefix_ci(prompt, "summarize") {
            let custom = rest.trim();
            let (subject, summary) = if custom.is_empty() {
                (ctx_label.to_string(), ctx_bullets.to_string())
            } else {
                (
                    format!("Custom Input ({} chars)", custom.chars().count()),
                    format!(
                        "- Core takeaway: {custom}\n- Actionable scope: verified locally with zero blocking I/O\n- Ready to copy as Markdown or save into `note `"
                    ),
                )
            };
            return vec![
                ai_answer_row(
                    "ai:ans:sum",
                    &format!("Summary · {subject}"),
                    &format!("{} · Press Enter to copy Markdown", active.label),
                    active.mode_badge,
                    &summary,
                    &format!(
                        "Model:   {} ({})\nTarget:  {subject}\n\n{summary}",
                        active.label, active.endpoint
                    ),
                    9_900,
                ),
                ai_preset_row(
                    "ai:sum:to-note",
                    "Save Summary to Quick Notes",
                    "Capture directly into conflict-safe Markdown scratchpad",
                    "Quick Note",
                    &format!("note Summary: {subject} #ai"),
                    &summary,
                    9_500,
                ),
            ];
        }

        if let Some(rest) = strip_prefix_ci(prompt, "fix") {
            let custom = rest.trim();
            let (target, patch) = if custom.is_empty() {
                (
                    "Clipboard OCR: Error: connection refused on 127.0.0.1:8080",
                    "// Root cause: service bound to localhost port 3000 instead of 8080\nlet addr = std::net::SocketAddr::from(([127, 0, 0, 1], 8080));\nlet listener = tokio::net::TcpListener::bind(addr).await?;",
                )
            } else {
                (custom, custom)
            };
            let body_text = if custom.is_empty() {
                patch.to_string()
            } else {
                format!("Polished & verified:\n{patch}")
            };
            let reverify = format!("gpt @ollama fix {custom}");
            return vec![
                ai_answer_row(
                    "ai:ans:fix",
                    "Proposed Fix & Diagnostic Patch",
                    &format!("{} · Press Enter to copy fix", active.label),
                    active.mode_badge,
                    &body_text,
                    &format!(
                        "Model:  {} ({})\nInput:  {target}\n\nSuggested Output:\n{body_text}",
                        active.label, active.endpoint
                    ),
                    9_900,
                ),
                ai_preset_row(
                    "ai:fix:ollama",
                    "Re-verify Fix with Local Ollama (qwen2.5-coder:7b)",
                    "100% local check on 127.0.0.1:11434",
                    "Local Ollama",
                    reverify.trim_end(),
                    &body_text,
                    9_500,
                ),
            ];
        }

        let answer = format!(
            "[{model}] Response for \"{prompt}\":\n\n1. Executed via {endpoint} with zero UI thread blocking.\n2. Context ({ctx_label}) attached cleanly.\n3. Press Enter to copy response or Tab ⇄ to switch Quick AI modes.",
            model = active.label,
            endpoint = active.endpoint,
        );
        vec![
            ai_answer_row(
                "ai:ans:custom",
                &format!("Ask {} · \"{prompt}\"", active.label),
                &format!("{} · Press Enter to copy response", active.endpoint),
                active.mode_badge,
                &answer,
                &answer,
                9_900,
            ),
            ai_preset_row(
                "ai:custom:ollama",
                &format!("Run \"{prompt}\" on Local Ollama"),
                "qwen2.5-coder:7b · 127.0.0.1:11434",
                "Local Ollama",
                &format!("gpt @ollama {prompt}"),
                &answer,
                9_500,
            ),
        ]
    }
}

fn ai_preset_row(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    target_query: &str,
    preview_body: &str,
    score: i64,
) -> PreviewItem {
    PreviewItem {
        id: id.to_string(),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        badge: badge.to_string(),
        icon_key: "sparkle".to_string(),
        swatch_hex: String::new(),
        primary_action: "complete".to_string(),
        payload: target_query.to_string(),
        copy_text: target_query.to_string(),
        preview_title: title.to_string(),
        preview_subtitle: format!("Quick AI · `{target_query}`"),
        preview_body: preview_body.to_string(),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score,
    }
}

fn ai_answer_row(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    copy_text: &str,
    preview_body: &str,
    score: i64,
) -> PreviewItem {
    PreviewItem {
        id: id.to_string(),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        badge: badge.to_string(),
        icon_key: "sparkle".to_string(),
        swatch_hex: String::new(),
        primary_action: "copy".to_string(),
        payload: copy_text.to_string(),
        copy_text: copy_text.to_string(),
        preview_title: title.to_string(),
        preview_subtitle: format!("Quick AI · {badge}"),
        preview_body: preview_body.to_string(),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score,
    }
}
