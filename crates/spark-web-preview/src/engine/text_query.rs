use super::casefmt::{capitalize, split_words, to_camel, to_pascal};
use super::color::{color_items, parse_color};
use super::contrast::{contrast_items, parse_contrast_pair};
use super::controls::strip_prefix_ci;
use super::hashing::{base64_decode, base64_encode, digest_all, format_digests, hash_row};
use super::qr::{clean_url, render_qr_ascii};
use super::{PreviewEngine, PreviewItem};
use crate::virtual_fs::{self, VirtualEntry};

impl PreviewEngine {
    pub(super) fn query_files(&self, raw: &str) -> Vec<PreviewItem> {
        let (dir_path, leaf) = virtual_fs::normalize_browse_query(raw);
        let lower_leaf = leaf.to_lowercase();
        let mut matches: Vec<&VirtualEntry> = self
            .entries
            .iter()
            .filter(|e| {
                e.parent == dir_path
                    && (lower_leaf.is_empty() || e.name.to_lowercase().contains(&lower_leaf))
            })
            .collect();
        matches.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        matches
            .into_iter()
            .enumerate()
            .map(|(idx, e)| PreviewItem {
                id: format!("fs:{}", e.path),
                title: e.name.clone(),
                subtitle: format!("{} · {}", e.kind_label, e.size_label),
                badge: if e.is_dir {
                    "Folder".to_string()
                } else {
                    e.size_label.clone()
                },
                icon_key: e.icon_key.clone(),
                swatch_hex: String::new(),
                primary_action: if e.is_dir {
                    "open_dir".to_string()
                } else {
                    "toast".to_string()
                },
                payload: if e.is_dir {
                    format!("{}/", e.path)
                } else {
                    format!("Opened {}", e.path)
                },
                copy_text: e.path.clone(),
                preview_title: e.preview_title.clone(),
                preview_subtitle: e.preview_subtitle.clone(),
                preview_body: e.preview_body.clone(),
                preview_path: e.path.clone(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_000 - (idx as i64 * 10),
            })
            .collect()
    }

    pub(super) fn query_hash(&self, body: &str) -> Vec<PreviewItem> {
        let trimmed = body.trim();
        let (mode, input) = if let Some(rest) = strip_prefix_ci(trimmed, "b64 ") {
            ("b64", rest.trim())
        } else if let Some(rest) = strip_prefix_ci(trimmed, "sha256 ") {
            ("sha256", rest.trim())
        } else if let Some(rest) = strip_prefix_ci(trimmed, "md5 ") {
            ("md5", rest.trim())
        } else if let Some(rest) = strip_prefix_ci(trimmed, "sm3 ") {
            ("sm3", rest.trim())
        } else {
            ("all", trimmed)
        };

        let sample = if input.is_empty() { "spark" } else { input };
        let (sha256, md5, sha1, sha512, blake2b, sm3) = digest_all(sample.as_bytes());
        let b64_enc = base64_encode(sample.as_bytes());
        let b64_dec = base64_decode(sample).and_then(|b| String::from_utf8(b).ok());

        let preview = format_digests(sample, sample.as_bytes());
        let mut out = Vec::new();
        if mode == "b64" {
            if let Some(decoded) = b64_dec {
                out.push(hash_row(
                    "hash:b64dec",
                    &decoded,
                    "Base64 Decoded UTF-8",
                    "Decode",
                    &decoded,
                    &preview,
                    9_800,
                ));
            }
            out.push(hash_row(
                "hash:b64enc",
                &b64_enc,
                &format!("Base64 Encoded of \"{sample}\""),
                "Base64",
                &b64_enc,
                &preview,
                9_600,
            ));
            return out;
        }

        let rows = [
            ("sha256", "SHA-256", sha256),
            ("md5", "MD5", md5),
            ("sm3", "SM3", sm3),
            ("blake2b", "BLAKE2b-256", blake2b),
            ("sha1", "SHA-1", sha1),
            ("sha512", "SHA-512", sha512),
        ];
        for (idx, (key, label, digest)) in rows.into_iter().enumerate() {
            if mode != "all" && mode != key {
                continue;
            }
            out.push(hash_row(
                &format!("hash:{key}"),
                &digest,
                &format!("{label} of \"{sample}\""),
                label,
                &digest,
                &preview,
                9_500 - (idx as i64 * 20),
            ));
        }
        out.push(hash_row(
            "hash:b64",
            &b64_enc,
            &format!("Base64 of \"{sample}\""),
            "Base64",
            &b64_enc,
            &preview,
            8_900,
        ));
        out
    }

    pub(super) fn query_color(&self, body: &str, allow_bare: bool) -> Vec<PreviewItem> {
        let trimmed = body.trim();
        let target = if trimmed.is_empty() {
            "#2B8CFF"
        } else {
            trimmed
        };
        if let Some((fg, bg)) = parse_contrast_pair(target, allow_bare) {
            return contrast_items(fg, bg, 9_700);
        }
        if let Some(parsed) = parse_color(target, allow_bare) {
            return color_items(&parsed, 9_500);
        }
        vec![PreviewItem {
            id: "color:hint".to_string(),
            title: "Try #2b8cff, #1e293b vs #ffffff, or rgb(99, 102, 241)".to_string(),
            subtitle: "Supports HEX, 0x, CSS named colors, RGB, HSL & WCAG 2.1 contrast".to_string(),
            badge: "Color".to_string(),
            icon_key: "palette".to_string(),
            swatch_hex: "#2B8CFF".to_string(),
            primary_action: "preset".to_string(),
            payload: "#1e293b vs #ffffff".to_string(),
            copy_text: "#2B8CFF".to_string(),
            preview_title: "Color & WCAG 2.1 Contrast".to_string(),
            preview_subtitle: "Live swatch, OKLCH & AA/AAA contrast audit".to_string(),
            preview_body: "Supported inputs:\n  #2b8cff   #fff   0xff6b35\n  #1e293b vs #ffffff   slate on white\n  white   gray   coral   indigo   emerald\n  rgb(43, 140, 255)   hsl(212, 100%, 58%)".to_string(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 8_000,
        }]
    }

    pub(super) fn query_case(&self, body: &str) -> Vec<PreviewItem> {
        let input = if body.trim().is_empty() {
            "sparkWebPreview"
        } else {
            body.trim()
        };
        let words = split_words(input);
        let camel = to_camel(&words);
        let pascal = to_pascal(&words);
        let snake = words.join("_");
        let kebab = words.join("-");
        let constant = words
            .iter()
            .map(|w| w.to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join("_");
        let title = words
            .iter()
            .map(|w| capitalize(w))
            .collect::<Vec<_>>()
            .join(" ");
        let preview = format!(
            "Input: \"{input}\"\n\ncamelCase:     {camel}\nPascalCase:    {pascal}\nsnake_case:    {snake}\nkebab-case:    {kebab}\nCONSTANT_CASE: {constant}\nTitle Case:    {title}"
        );
        [
            ("camelCase", camel),
            ("snake_case", snake),
            ("kebab-case", kebab),
            ("PascalCase", pascal),
            ("CONSTANT_CASE", constant),
            ("Title Case", title),
        ]
        .into_iter()
        .enumerate()
        .map(|(idx, (label, val))| PreviewItem {
            id: format!("case:{label}"),
            title: val.clone(),
            subtitle: format!("{label} · Press Enter to copy"),
            badge: label.to_string(),
            icon_key: "text-aa".to_string(),
            swatch_hex: String::new(),
            primary_action: "copy".to_string(),
            payload: val.clone(),
            copy_text: val,
            preview_title: "Case Converter".to_string(),
            preview_subtitle: format!("Transformed \"{input}\""),
            preview_body: preview.clone(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_500 - (idx as i64 * 10),
        })
        .collect()
    }

    pub(super) fn query_qr(&self, body: &str) -> Vec<PreviewItem> {
        let trimmed = body.trim();
        let (target, source_label) = if trimmed.is_empty() {
            (
                clean_url(&self.active_tab_url),
                "Active Browser Tab (Auto-Synced)",
            )
        } else {
            (trimmed.to_string(), "Custom Text / URL")
        };
        let matrix = render_qr_ascii(&target);
        vec![PreviewItem {
            id: "qr:live".to_string(),
            title: format!("QR Code · {target}"),
            subtitle: format!("{source_label} · Pure-Rust qrcode engine"),
            badge: "QR".to_string(),
            icon_key: "qrcode".to_string(),
            swatch_hex: String::new(),
            primary_action: "copy".to_string(),
            payload: target.clone(),
            copy_text: target.clone(),
            preview_title: "QR Code Preview".to_string(),
            preview_subtitle: format!("{} bytes · Pure-Rust QR Matrix", target.len()),
            preview_body: format!("{matrix}\n\nPayload: {target}"),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_600,
        }]
    }
}
