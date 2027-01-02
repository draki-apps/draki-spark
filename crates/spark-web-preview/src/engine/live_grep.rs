use super::{PreviewEngine, PreviewItem};

impl PreviewEngine {
    pub(super) fn query_live_grep(&self, body: &str) -> Vec<PreviewItem> {
        let needle = body.trim();
        let effective = if needle.is_empty() { "gpui" } else { needle };
        let lower = effective.to_lowercase();
        let mut out = Vec::new();

        for entry in &self.entries {
            if entry.is_dir {
                continue;
            }
            for (line_idx, line) in entry.preview_body.lines().enumerate() {
                if line.to_lowercase().contains(&lower) {
                    let line_no = line_idx + 1;
                    let snippet = line.trim();
                    out.push(PreviewItem {
                        id: format!("rg:{}:{line_no}", entry.path),
                        title: format!("{}:{line_no} · {snippet}", entry.name),
                        subtitle: format!("{} · Context-pinned ripgrep", entry.path),
                        badge: format!("L{line_no}"),
                        icon_key: "file-code".to_string(),
                        swatch_hex: String::new(),
                        primary_action: "copy".to_string(),
                        payload: format!("{}:{line_no}", entry.path),
                        copy_text: format!("{}:{line_no}", entry.path),
                        preview_title: format!("{} (Line {line_no})", entry.name),
                        preview_subtitle: format!("{} · Matched \"{effective}\"", entry.path),
                        preview_body: format!(
                            ">> Line {line_no}: {snippet}\n\nFull File ({}):\n{}",
                            entry.path, entry.preview_body
                        ),
                        preview_path: entry.path.clone(),
                        control_kind: String::new(),
                        control_key: String::new(),
                        control_on: false,
                        control_value: String::new(),
                        choice_a: String::new(),
                        choice_b: String::new(),
                        choice_c: String::new(),
                        score: 9_500 - (out.len() as i64 * 15),
                    });
                    if out.len() >= 10 {
                        return out;
                    }
                }
            }
        }

        if out.is_empty() {
            out.push(PreviewItem {
                id: "rg:empty".to_string(),
                title: format!("No ripgrep matches for \"{effective}\""),
                subtitle: "Try `rg gpui`, `rg wasm`, `rg Keychain`, or `rg version`".to_string(),
                badge: "0 hits".to_string(),
                icon_key: "file-code".to_string(),
                swatch_hex: String::new(),
                primary_action: "preset".to_string(),
                payload: "rg gpui".to_string(),
                copy_text: "rg gpui".to_string(),
                preview_title: "Live Grep (ripgrep)".to_string(),
                preview_subtitle: "Pinned to ~/projects/spark".to_string(),
                preview_body: "Type any keyword after `rg ` to search across virtual workspace files in real time.".to_string(),
                preview_path: "~/projects/spark".to_string(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 8_000,
            });
        }
        out
    }
}
