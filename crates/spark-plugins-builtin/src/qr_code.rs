//! QR codes for the active browser tab or any typed payload.
//!
//! `icon_key` is `"qrcode"` so the shell can map a crisp Phosphor `QrCodeIcon`.
//! `"globe"` and `"plugin"` already render everywhere; `"qrcode"` is the dedicated key.
//!
//! Registry wiring lives outside this file:
//! - `QrCodePlugin::new()` goes in `installed_plugins`
//! - untriggered id `"qr-code"` calls [`QrCodePlugin::matches_global_query`]
//! - on summon, [`QrCodePlugin::set_active_browser_tab`] receives the frontmost
//!   Chrome / Arc / Safari / Brave / Edge / Vivaldi tab, or `None` otherwise

#![cfg_attr(not(test), allow(dead_code))]

use std::path::{Path, PathBuf};

use anyhow::Context;
use qrcode::render::unicode::Dense1x2;
use qrcode::{Color, QrCode};
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

/// Phones struggle past this size. Longer text becomes a hint instead of a panic.
const MAX_QR_BYTES: usize = 2900;
const QUIET_MODULES: usize = 4;
const TARGET_PX: usize = 512;
const PNG_SIG: &[u8] = b"\x89PNG\r\n\x1a\n";

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "qr-code",
    name: "QR Code",
    description: "Generate scannable QR codes from active browser URL or text",
    trigger: "qr",
    icon_key: "qrcode",
    accent_hex: "#10B981",
    category: "Utilities",
    placeholder: "Enter URL or text (empty uses active browser tab URL)",
    debounce_ms: 60,
};

enum Payload<'a> {
    Implicit,
    Explicit(&'a str),
    BareUrl(String),
}

enum RenderMode<'a> {
    ActiveTab { title: &'a str },
    Custom { score: i64 },
}

/// Generates a scannable PNG for the active browser tab or typed text.
pub struct QrCodePlugin {
    active_tab: std::sync::Mutex<Option<(String, String)>>,
    cache_dir: std::sync::Mutex<Option<PathBuf>>,
}

impl Default for QrCodePlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl QrCodePlugin {
    pub fn new() -> Self {
        Self {
            active_tab: std::sync::Mutex::new(None),
            cache_dir: std::sync::Mutex::new(None),
        }
    }

    /// Remember the frontmost browser tab. `None` url clears it.
    pub fn set_active_browser_tab(&self, title: Option<String>, url: Option<String>) {
        let tab = url.and_then(|url| {
            let url = url.trim().to_owned();
            if url.is_empty() {
                return None;
            }
            let title = title.unwrap_or_default().trim().to_owned();
            Some((title, url))
        });
        *util::lock(&self.active_tab) = tab;
    }

    /// Matches QR commands (`二维码`, `扫码`, `qrcode`, `qr code`) and pasted/typed URLs.
    ///
    /// Unrelated text returns `false` even when a browser tab is active.
    pub fn matches_global_query(&self, query: &str) -> bool {
        qr_command(query).is_some() || looks_like_url(query).is_some()
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let Some(payload) = payload_from(ctx) else {
            return Vec::new();
        };
        match payload {
            Payload::Implicit => {
                if let Some((title, url)) = self.active_tab() {
                    self.render_items(&url, RenderMode::ActiveTab { title: &title })
                } else {
                    vec![enter_hint()]
                }
            }
            Payload::Explicit(text) => self.render_items(text, RenderMode::Custom { score: 1_600 }),
            Payload::BareUrl(url) => self.render_items(&url, RenderMode::Custom { score: 1_250 }),
        }
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        match action_id {
            "preview" => Ok(PluginActionOutcome {
                close_launcher: false,
                toast: Some("Scan QR code in preview pane".to_owned()),
                ..PluginActionOutcome::default()
            }),
            "save-desktop" => save_desktop(payload),
            other => anyhow::bail!("unsupported qr action `{other}`"),
        }
    }

    fn active_tab(&self) -> Option<(String, String)> {
        util::lock(&self.active_tab).clone()
    }

    fn cache_root(&self) -> PathBuf {
        util::lock(&self.cache_dir)
            .clone()
            .unwrap_or_else(default_cache_dir)
    }

    fn render_items(&self, content: &str, mode: RenderMode<'_>) -> Vec<SearchItem> {
        if content.len() > MAX_QR_BYTES {
            return vec![too_long_hint(content.len())];
        }
        match self.render_item(content, mode) {
            Ok(item) => vec![item],
            Err(_) => vec![encode_hint()],
        }
    }

    fn render_item(&self, content: &str, mode: RenderMode<'_>) -> anyhow::Result<SearchItem> {
        let code = QrCode::new(content.as_bytes()).context("encode qr")?;
        let path = ensure_cached_png(content, &code, &self.cache_root())?;
        let path_string = path.to_string_lossy().into_owned();
        let ascii = code
            .render::<Dense1x2>()
            .quiet_zone(true)
            .module_dimensions(1, 1)
            .build();
        let (title, badge, score) = match mode {
            RenderMode::ActiveTab { title } => (
                active_title(title, content),
                Some("Active Tab".to_owned()),
                1_600,
            ),
            RenderMode::Custom { score } => {
                (custom_title(content), Some(custom_badge(content)), score)
            }
        };
        Ok(util::draft_item(ItemDraft {
            id: format!("qr-code:{:016x}", cache_key(content)),
            title,
            subtitle: format!(
                "{} · Scan directly in preview pane",
                util::truncate_chars(content, 140)
            ),
            kind: ItemKind::File,
            icon_key: META.icon_key.to_owned(),
            path: Some(path_string.clone()),
            preview_text: Some(preview_body(content, &ascii)),
            badge,
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: META.id.to_owned(),
                action_id: "preview".to_owned(),
                payload: path_string.clone(),
            },
            secondary: secondary_actions(content, &path_string),
        }))
    }
}

impl BuiltinPlugin for QrCodePlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

fn payload_from(ctx: &QueryContext) -> Option<Payload<'_>> {
    if let Some(trigger) = util::normalized_trigger(ctx) {
        if !trigger.eq_ignore_ascii_case(META.trigger) {
            return None;
        }
        let text = util::search_text(ctx).trim();
        return Some(if text.is_empty() {
            Payload::Implicit
        } else {
            Payload::Explicit(text)
        });
    }
    if let Some(command) = qr_command(util::search_text(ctx)) {
        return Some(if command.is_empty() {
            Payload::Implicit
        } else {
            Payload::Explicit(command)
        });
    }
    looks_like_url(util::search_text(ctx)).map(Payload::BareUrl)
}

fn looks_like_url(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let candidate = if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_owned()
    } else if lower.starts_with("www.") {
        format!("https://{trimmed}")
    } else {
        return None;
    };
    let parsed = url::Url::parse(&candidate).ok()?;
    let host = parsed.host_str()?;
    if host.eq_ignore_ascii_case("localhost") || host.contains('.') {
        Some(candidate)
    } else {
        None
    }
}

fn qr_command(query: &str) -> Option<&str> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    for prefix in ["qr code", "qr-code", "qr_code", "qrcode", "qr"] {
        if let Some(rest) = boundary_prefix(query, prefix) {
            return Some(rest);
        }
    }
    for prefix in ["生成二维码", "二维码", "扫码"] {
        if let Some(rest) = boundary_prefix(query, prefix) {
            return Some(rest);
        }
    }
    if query.chars().count() <= 16 && (query.contains("二维码") || query.contains("扫码")) {
        return Some("");
    }
    None
}

fn boundary_prefix<'a>(query: &'a str, prefix: &str) -> Option<&'a str> {
    let matched = if prefix.is_ascii() {
        query.len() >= prefix.len()
            && query
                .as_bytes()
                .iter()
                .zip(prefix.as_bytes())
                .all(|(actual, expected)| actual.to_ascii_lowercase() == *expected)
    } else {
        query.starts_with(prefix)
    };
    if !matched {
        return None;
    }
    let rest = query.get(prefix.len()..)?;
    if rest.is_empty() || rest.starts_with(|ch: char| ch.is_whitespace()) {
        Some(rest.trim())
    } else {
        None
    }
}

fn active_title(title: &str, url: &str) -> String {
    let title = title.trim();
    if title.is_empty() {
        format!("QR Code · {}", host_or_text(url))
    } else {
        format!("QR Code · {}", util::truncate_chars(title, 80))
    }
}

fn custom_title(content: &str) -> String {
    format!("QR Code · {}", host_or_text(content))
}

fn host_or_text(value: &str) -> String {
    url_host(value).unwrap_or_else(|| util::truncate_chars(value.trim(), 48))
}

fn url_host(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else if trimmed.to_ascii_lowercase().starts_with("www.") {
        format!("https://{trimmed}")
    } else {
        return None;
    };
    url::Url::parse(&with_scheme)
        .ok()
        .and_then(|parsed| parsed.host_str().map(ToOwned::to_owned))
}

fn custom_badge(content: &str) -> String {
    let lower = content.trim().to_ascii_lowercase();
    if lower.starts_with("wifi:") {
        "Wi-Fi".to_owned()
    } else if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("www.")
    {
        "URL".to_owned()
    } else {
        "Text".to_owned()
    }
}

fn preview_body(content: &str, ascii: &str) -> String {
    let inline = util::truncate_chars(&content.replace('`', "'"), 240);
    let art = util::truncate_chars(ascii, 1_800);
    format!("### QR Code\n\n`{inline}`\n\n{art}")
}

fn secondary_actions(content: &str, png_path: &str) -> Vec<spark_core::NamedAction> {
    vec![
        util::named_with_icon(
            "copy-text",
            "Copy Text / URL",
            "⌘C",
            "copy",
            ItemAction::CopyText {
                text: content.to_owned(),
            },
        ),
        util::named_with_icon(
            "save-desktop",
            "Save QR to Desktop",
            "⌘⇧S",
            "image",
            ItemAction::ExecutePlugin {
                plugin_id: META.id.to_owned(),
                action_id: "save-desktop".to_owned(),
                payload: png_path.to_owned(),
            },
        ),
        util::named_with_icon(
            "reveal",
            "Reveal QR Image",
            "⌥⌘R",
            "finder",
            ItemAction::RevealInFinder {
                path: png_path.to_owned(),
            },
        ),
        util::named_with_icon(
            "open-external",
            "Open QR Externally",
            "⇧↩",
            "folder",
            ItemAction::OpenPath {
                path: png_path.to_owned(),
            },
        ),
    ]
}

fn enter_hint() -> SearchItem {
    hint_item(
        "qr-code:hint",
        "Enter URL or text for QR Code",
        "Type a URL, Wi-Fi string, or any text. Empty qr uses the active browser tab.",
    )
}

fn too_long_hint(len: usize) -> SearchItem {
    hint_item(
        "qr-code:hint:too-long",
        "QR text is too long",
        &format!(
            "{len} bytes is over the {MAX_QR_BYTES}-byte scan limit. Shorten the URL or text."
        ),
    )
}

fn encode_hint() -> SearchItem {
    hint_item(
        "qr-code:hint:encode",
        "Couldn't build that QR code",
        "That text is too dense for a scannable code. Shorten it and try again.",
    )
}

fn hint_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: Some(format!("### QR Code\n\n{subtitle}")),
        badge: Some("qr".to_owned()),
        score: 1,
        primary: ItemAction::CompleteQuery {
            query: format!("{} ", META.trigger),
        },
        secondary: Vec::new(),
    })
}

fn default_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
        .join("qr")
}

fn ensure_cached_png(content: &str, code: &QrCode, directory: &Path) -> anyhow::Result<PathBuf> {
    let path = directory.join(format!("{:016x}.png", cache_key(content)));
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.is_file()
        && meta.len() > 32
    {
        return Ok(path);
    }
    util::write_atomic(&path, &render_png(code))?;
    Ok(path)
}

fn render_png(code: &QrCode) -> Vec<u8> {
    let modules = code.width();
    let scale = module_scale(modules);
    let side = modules + QUIET_MODULES * 2;
    let dim = side * scale;
    let colors = code.to_colors();
    let row_bytes = dim * 3;
    let mut raw = Vec::with_capacity(dim * (row_bytes + 1));
    let mut row = vec![255_u8; row_bytes];
    for y in 0..dim {
        row.fill(255);
        let module_y = y / scale;
        if (QUIET_MODULES..QUIET_MODULES + modules).contains(&module_y) {
            let cell_y = module_y - QUIET_MODULES;
            for module_x in 0..modules {
                if colors[cell_y * modules + module_x] == Color::Light {
                    continue;
                }
                let origin = (module_x + QUIET_MODULES) * scale * 3;
                for step in 0..scale {
                    let start = origin + step * 3;
                    row[start] = 0;
                    row[start + 1] = 0;
                    row[start + 2] = 0;
                }
            }
        }
        raw.push(0);
        raw.extend_from_slice(&row);
    }
    let width = u32::try_from(dim).unwrap_or(u32::MAX);
    encode_png(width, width, &raw)
}

fn module_scale(modules: usize) -> usize {
    let side = modules + QUIET_MODULES * 2;
    (TARGET_PX / side).max(1)
}

/// 8-bit RGB PNG. IDAT is a zlib stream of uncompressed DEFLATE stored blocks.
fn encode_png(width: u32, height: u32, raw: &[u8]) -> Vec<u8> {
    let mut ihdr = [0_u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 2;
    let mut png = Vec::with_capacity(raw.len() + 96);
    png.extend_from_slice(PNG_SIG);
    push_chunk(&mut png, *b"IHDR", &ihdr);
    push_chunk(&mut png, *b"IDAT", &zlib_store(raw));
    push_chunk(&mut png, *b"IEND", &[]);
    png
}

fn push_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xFFFF_FFFF, &kind);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    out.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0;
    loop {
        let end = (offset + 65_535).min(data.len());
        let chunk = &data[offset..end];
        let last = end == data.len();
        out.push(u8::from(last));
        let len = u16::try_from(chunk.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
        offset = end;
        if last {
            break;
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u64 = 65_521;
    let mut a = 1_u64;
    let mut b = 0_u64;
    for &byte in data {
        a += u64::from(byte);
        b += a;
    }
    a %= MOD;
    b %= MOD;
    u32::try_from((b << 16) | a).unwrap_or(0)
}

fn crc32(data: &[u8]) -> u32 {
    !crc32_update(0xFFFF_FFFF, data)
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn cache_key(content: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in b"spark-qr-v1\0".iter().chain(content.as_bytes()) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn save_desktop(payload: &str) -> anyhow::Result<PluginActionOutcome> {
    let source = Path::new(payload.trim());
    if !source.is_file() {
        anyhow::bail!("qr image is missing");
    }
    let dest = save_qr_into(&desktop_dir(), source)?;
    let name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Spark QR.png".to_owned());
    Ok(PluginActionOutcome {
        close_launcher: true,
        toast: Some(format!("Saved {name} to Desktop")),
        ..PluginActionOutcome::default()
    })
}

fn desktop_dir() -> PathBuf {
    dirs::desktop_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir)
}

fn save_qr_into(directory: &Path, source: &Path) -> anyhow::Result<PathBuf> {
    let bytes = std::fs::read(source).with_context(|| format!("read {}", source.display()))?;
    if !bytes.starts_with(PNG_SIG) {
        anyhow::bail!("qr image is not a PNG");
    }
    std::fs::create_dir_all(directory)
        .with_context(|| format!("create {}", directory.display()))?;
    let dest = spark_qr_destination(directory);
    util::write_atomic(&dest, &bytes)?;
    Ok(dest)
}

fn spark_qr_destination(directory: &Path) -> PathBuf {
    let first = directory.join("Spark QR.png");
    if !first.exists() {
        return first;
    }
    for index in 2..10_000 {
        let candidate = directory.join(format!("Spark QR ({index}).png"));
        if !candidate.exists() {
            return candidate;
        }
    }
    directory.join("Spark QR (10000).png")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ParsedPng {
        width: u32,
        height: u32,
        raw: Vec<u8>,
    }

    fn triggered(terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                "qr".to_owned()
            } else {
                format!("qr {terms}")
            },
            trigger: Some("qr".to_owned()),
            terms: terms.to_owned(),
            limit: 8,
        }
    }

    fn global(raw: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: raw.to_owned(),
            trigger: None,
            terms: raw.to_owned(),
            limit: 8,
        }
    }

    fn plugin_in(dir: &Path) -> QrCodePlugin {
        let plugin = QrCodePlugin::new();
        *util::lock(&plugin.cache_dir) = Some(dir.to_path_buf());
        plugin
    }

    fn parse_png(bytes: &[u8]) -> ParsedPng {
        assert!(bytes.starts_with(PNG_SIG), "png signature");
        let mut offset = 8;
        let mut width = 0;
        let mut height = 0;
        let mut color_type = 0_u8;
        let mut idat = Vec::new();
        while offset + 12 <= bytes.len() {
            let len = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
            let kind = &bytes[offset + 4..offset + 8];
            let data = &bytes[offset + 8..offset + 8 + len];
            let stored = crc32(&[&bytes[offset + 4..offset + 8], data].concat());
            let file_crc = u32::from_be_bytes(
                bytes[offset + 8 + len..offset + 12 + len]
                    .try_into()
                    .unwrap(),
            );
            assert_eq!(stored, file_crc, "crc {}", String::from_utf8_lossy(kind));
            if kind == b"IHDR" {
                width = u32::from_be_bytes(data[0..4].try_into().unwrap());
                height = u32::from_be_bytes(data[4..8].try_into().unwrap());
                color_type = data[9];
            } else if kind == b"IDAT" {
                idat.extend_from_slice(data);
            } else if kind == b"IEND" {
                break;
            }
            offset += 12 + len;
        }
        assert_eq!(color_type, 2, "rgb truecolor");
        let raw = inflate_store(&idat);
        assert_eq!(raw.len(), height as usize * (width as usize * 3 + 1));
        ParsedPng { width, height, raw }
    }

    fn inflate_store(zlib: &[u8]) -> Vec<u8> {
        assert!(zlib.len() > 6, "zlib header");
        assert_eq!(zlib[0], 0x78);
        assert_eq!((u32::from(zlib[0]) * 256 + u32::from(zlib[1])) % 31, 0);
        let mut index = 2;
        let mut out = Vec::new();
        loop {
            let header = zlib[index];
            index += 1;
            let len = u16::from_le_bytes([zlib[index], zlib[index + 1]]) as usize;
            index += 2;
            let nlen = u16::from_le_bytes([zlib[index], zlib[index + 1]]);
            index += 2;
            assert_eq!(nlen, !u16::try_from(len).unwrap_or(0));
            out.extend_from_slice(&zlib[index..index + len]);
            index += len;
            if header & 1 == 1 {
                break;
            }
        }
        let adler = u32::from_be_bytes(zlib[index..index + 4].try_into().unwrap());
        assert_eq!(adler, adler32(&out));
        out
    }

    fn corner_rgb(parsed: &ParsedPng) -> (u8, u8, u8) {
        let raw = &parsed.raw;
        assert_eq!(raw[0], 0, "filter none");
        (raw[1], raw[2], raw[3])
    }

    fn assert_quiet_and_finder(parsed: &ParsedPng, modules: usize) {
        let dim = parsed.width as usize;
        assert_eq!(parsed.width, parsed.height);
        assert!(dim >= 256, "dim {dim}");
        assert!(dim <= TARGET_PX, "dim {dim}");
        let side = modules + QUIET_MODULES * 2;
        assert_eq!(dim % side, 0);
        let scale = dim / side;
        let stride = dim * 3 + 1;
        for y in 0..(QUIET_MODULES * scale) {
            let row = &parsed.raw[y * stride + 1..(y + 1) * stride];
            assert!(row.iter().all(|byte| *byte == 255), "quiet row {y}");
        }
        let y = QUIET_MODULES * scale;
        let row = &parsed.raw[y * stride + 1..(y + 1) * stride];
        let x = QUIET_MODULES * scale * 3;
        assert_eq!(&row[x..x + 3], &[0, 0, 0], "finder module");
    }

    #[test]
    fn checksum_vectors_match_png_and_zlib() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn encodes_url_chinese_and_wifi_pngs_and_hits_cache() {
        let dir = tempfile::tempdir().unwrap();
        let samples = [
            "https://github.com/draki-apps/spark",
            "Hello 中文",
            "WIFI:T:WPA;S:MyNet;P:pass;;",
        ];
        for sample in samples {
            let code = QrCode::new(sample.as_bytes()).unwrap();
            let path = ensure_cached_png(sample, &code, dir.path()).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let parsed = parse_png(&bytes);
            assert_eq!(corner_rgb(&parsed), (255, 255, 255));
            assert_quiet_and_finder(&parsed, code.width());
            let mut corrupt = bytes.clone();
            corrupt[20] ^= 0x5a;
            std::fs::write(&path, &corrupt).unwrap();
            let again = ensure_cached_png(sample, &code, dir.path()).unwrap();
            assert_eq!(again, path);
            assert_eq!(std::fs::read(&path).unwrap(), corrupt);
        }
    }

    #[tokio::test]
    async fn active_tab_fills_empty_qr_and_global_chinese_query() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = plugin_in(dir.path());
        let cancel = CancellationToken::new();
        plugin.set_active_browser_tab(
            Some("  ".to_owned()),
            Some(" https://github.com/draki-apps/spark ".to_owned()),
        );
        let empty = plugin.run_query(&triggered(""), &cancel).await;
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].title, "QR Code · github.com");
        assert!(
            empty[0]
                .subtitle
                .contains("https://github.com/draki-apps/spark")
        );
        assert!(empty[0].subtitle.contains("Scan directly in preview pane"));
        assert_eq!(empty[0].badge.as_deref(), Some("Active Tab"));
        assert_eq!(empty[0].kind, ItemKind::File);
        assert_eq!(empty[0].icon_key, "qrcode");
        let ItemAction::ExecutePlugin {
            plugin_id,
            action_id,
            payload: path,
        } = &empty[0].primary_action
        else {
            panic!("primary should keep QR in the preview pane instead of opening externally");
        };
        assert_eq!(plugin_id, "qr-code");
        assert_eq!(action_id, "preview");
        assert!(path.ends_with(".png"));
        let preview_outcome = plugin.run_execute("preview", path, &cancel).await.unwrap();
        assert!(!preview_outcome.close_launcher);
        let parsed = parse_png(&std::fs::read(path).unwrap());
        assert_eq!(corner_rgb(&parsed), (255, 255, 255));
        assert!(parsed.width >= 256);
        let labels: Vec<_> = empty[0]
            .secondary_actions
            .iter()
            .map(|action| action.label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "Copy Text / URL",
                "Save QR to Desktop",
                "Reveal QR Image",
                "Open QR Externally"
            ]
        );
        assert!(
            empty[0]
                .preview_text
                .as_deref()
                .unwrap()
                .contains("### QR Code")
        );
        assert!(
            empty[0]
                .preview_text
                .as_deref()
                .unwrap()
                .contains("github.com/draki-apps/spark")
        );

        plugin.set_active_browser_tab(
            Some("Rust Docs".to_owned()),
            Some("https://example.com/docs".to_owned()),
        );
        let global_hit = plugin.run_query(&global("二维码"), &cancel).await;
        assert_eq!(global_hit[0].title, "QR Code · Rust Docs");
        assert_eq!(global_hit[0].badge.as_deref(), Some("Active Tab"));
        assert!(
            global_hit[0]
                .subtitle
                .starts_with("https://example.com/docs")
        );

        let typed = plugin.run_query(&triggered("Hello 中文"), &cancel).await;
        assert_eq!(typed[0].badge.as_deref(), Some("Text"));
        assert!(!typed[0].title.contains("Rust Docs"));
        assert!(
            typed[0]
                .preview_text
                .as_deref()
                .unwrap()
                .contains("Hello 中文")
        );

        plugin.set_active_browser_tab(None, None);
        let hint = plugin.run_query(&triggered(""), &cancel).await;
        assert_eq!(hint[0].title, "Enter URL or text for QR Code");
        assert!(matches!(
            hint[0].primary_action,
            ItemAction::CompleteQuery { ref query } if query == "qr "
        ));
        let phrase = plugin.run_query(&global("生成二维码"), &cancel).await;
        assert_eq!(phrase[0].title, "Enter URL or text for QR Code");
        assert!(
            plugin
                .run_query(&global("打开计算器"), &cancel)
                .await
                .is_empty()
        );
        assert!(plugin.matches_global_query("扫码"));
        assert!(plugin.matches_global_query("qrcode"));
        assert!(plugin.matches_global_query("QR Code"));
        assert!(plugin.matches_global_query("https://github.com/draki-apps/spark"));
        assert!(plugin.matches_global_query("www.example.com/docs"));
        let bare_url = plugin
            .run_query(&global("https://github.com/draki-apps/spark"), &cancel)
            .await;
        assert_eq!(bare_url.len(), 1);
        assert_eq!(bare_url[0].title, "QR Code · github.com");
        assert_eq!(bare_url[0].badge.as_deref(), Some("URL"));
        assert!(!plugin.matches_global_query("required"));
        assert!(!plugin.matches_global_query("hello world"));
        assert!(!plugin.matches_global_query(""));
    }

    #[test]
    fn save_to_desktop_names_do_not_clobber() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            spark_qr_destination(dir.path()).file_name().unwrap(),
            "Spark QR.png"
        );
        let source = dir.path().join("source.png");
        let png = encode_png(1, 1, &[0, 255, 255, 255]);
        std::fs::write(&source, &png).unwrap();
        let first = save_qr_into(dir.path(), &source).unwrap();
        let second = save_qr_into(dir.path(), &source).unwrap();
        let third = save_qr_into(dir.path(), &source).unwrap();
        assert_eq!(first.file_name().unwrap(), "Spark QR.png");
        assert_eq!(second.file_name().unwrap(), "Spark QR (2).png");
        assert_eq!(third.file_name().unwrap(), "Spark QR (3).png");
        assert_eq!(std::fs::read(&third).unwrap(), png);
        assert_eq!(
            spark_qr_destination(dir.path()).file_name().unwrap(),
            "Spark QR (4).png"
        );
    }

    #[tokio::test]
    async fn huge_payload_is_a_hint_and_unknown_actions_fail() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = plugin_in(dir.path());
        let cancel = CancellationToken::new();
        let huge = "a".repeat(MAX_QR_BYTES + 1);
        let items = plugin.run_query(&triggered(&huge), &cancel).await;
        assert_eq!(items.len(), 1);
        assert!(items[0].id.contains("hint"));
        assert!(items[0].subtitle.contains("2900"));
        assert!(matches!(
            items[0].primary_action,
            ItemAction::CompleteQuery { .. }
        ));
        assert!(dir.path().read_dir().unwrap().next().is_none());

        let dense = "ÿ".repeat(1_200);
        assert!(dense.len() > 2_331 && dense.len() <= MAX_QR_BYTES);
        let failed = plugin.run_query(&triggered(&dense), &cancel).await;
        assert!(failed[0].id.contains("hint"));
        assert!(matches!(
            failed[0].primary_action,
            ItemAction::CompleteQuery { .. }
        ));

        let missing = plugin
            .run_execute("save-desktop", "/no/such/spark-qr.png", &cancel)
            .await;
        assert!(missing.is_err());
        let unknown = plugin.run_execute("nope", "", &cancel).await;
        assert!(unknown.is_err());
    }
}
