//! Strip tracking parameters and clip browser pages as Markdown.
//!
//! Registry wiring lives outside this file:
//! - `WebClipperPlugin::new()` goes in `installed_plugins`
//! - untriggered id `"web-clipper"` calls [`WebClipperPlugin::matches_global_query`]
//! - on summon, [`WebClipperPlugin::set_active_browser_tab`] receives the frontmost
//!   Chrome / Arc / Safari / Brave / Edge / Vivaldi tab, or `None` otherwise

#![cfg_attr(not(test), allow(dead_code))]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::util::{self, BuiltinPlugin, ItemDraft};

const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
const MAX_DOM_DEPTH: usize = 48;
const APPLESCRIPT_BUDGET: Duration = Duration::from_millis(1_200);
const FIELD_SEP: char = '\u{1f}';

const KEYWORDS: &[&str] = &[
    "clean url",
    "strip tracking",
    "去追踪",
    "干净链接",
    "净化链接",
    "剪藏",
    "clip page",
    "markdown clip",
    "复制md",
    "网页转markdown",
];

/// Unambiguous tracker names. `utm_` is matched as a prefix.
/// Content keys such as `v`, `q`, `t`, `page`, `id`, `p`, and `mid` are not listed.
const TRACKING: &[&str] = &[
    "_hsenc",
    "_hsmi",
    "chksm",
    "dclid",
    "fbclid",
    "from_spmid",
    "gbraid",
    "gclid",
    "igsh",
    "igshid",
    "isappinstalled",
    "mc_cid",
    "mc_eid",
    "mkt_tok",
    "msclkid",
    "ref_src",
    "ref_url",
    "share_from",
    "share_medium",
    "share_plat",
    "share_session_id",
    "share_source",
    "share_tag",
    "si",
    "spm",
    "spm_id_from",
    "ttclid",
    "twclid",
    "vd_source",
    "wbraid",
    "wx_header",
    "yclid",
];

/// Static JavaScript. No page data is interpolated into the AppleScript string.
const EXTRACT_JS: &str = "(function(){var node=document.querySelector('article')||document.querySelector('main')||document.body;var html=node?node.innerHTML:'';return (document.title||'')+String.fromCharCode(31)+html;})()";

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "web-clipper",
    name: "Web Clipper",
    description: "Strip tracking params and clip active browser tabs as Markdown",
    trigger: "clip",
    icon_key: "globe",
    accent_hex: "#10B981",
    category: "Web",
    placeholder: "Clean URL or clip active tab as Markdown",
    debounce_ms: 40,
};

/// A URL after known tracking parameters have been removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanUrlResult {
    pub original: String,
    pub cleaned: String,
    pub removed_params: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveTab {
    title: String,
    url: String,
    browser_bundle_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowserKind {
    Chromium,
    Safari,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ClipPayload {
    url: String,
    title: String,
    active_tab: bool,
    #[serde(default)]
    browser_bundle_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExtractedPage {
    title: String,
    html: String,
}

#[derive(Debug)]
enum FetchError {
    Cancelled,
    Unavailable,
    Private,
}

enum FetchFail {
    Private,
    Unavailable,
}

/// Strips tracking params and clips the active browser tab, or a typed URL, as Markdown.
#[derive(Clone, Default)]
pub struct WebClipperPlugin {
    active_tab: Arc<Mutex<Option<ActiveTab>>>,
}

impl WebClipperPlugin {
    pub fn new() -> Self {
        Self::default()
    }

    /// Remember the frontmost browser tab. An empty or missing URL clears it.
    pub fn set_active_browser_tab(
        &self,
        title: Option<String>,
        url: Option<String>,
        browser_bundle_id: Option<String>,
    ) {
        let tab = url.and_then(|url| {
            let url = url.trim().to_owned();
            if url.is_empty() {
                return None;
            }
            let title = collapse_ws(title.unwrap_or_default().trim());
            let browser_bundle_id = browser_bundle_id.and_then(|bundle| {
                let bundle = bundle.trim();
                (!bundle.is_empty()).then(|| bundle.to_owned())
            });
            Some(ActiveTab {
                title,
                url,
                browser_bundle_id,
            })
        });
        *util::lock(&self.active_tab) = tab;
    }

    /// English and Chinese summons, plus a pasted `http(s)` URL that still has trackers.
    pub fn matches_global_query(&self, query: &str) -> bool {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return false;
        }
        query_has_keyword(trimmed) || url_has_tracker(trimmed)
    }

    fn active(&self) -> Option<ActiveTab> {
        util::lock(&self.active_tab).clone()
    }

    async fn run_query(&self, ctx: &QueryContext, cancel: &CancellationToken) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let triggered = util::normalized_trigger(ctx)
            .is_some_and(|trigger| trigger.eq_ignore_ascii_case(META.trigger));
        let text = util::search_text(ctx);
        if !triggered && !self.matches_global_query(text) {
            return Vec::new();
        }
        if let Some(token) = scheme_token(text) {
            if clean_url(token).is_some() {
                return items_for_target(&ClipTarget {
                    url: token.to_owned(),
                    title: String::new(),
                    active_tab: false,
                    browser_bundle_id: None,
                });
            }
            return vec![rejected_url_item(token)];
        }
        if let Some(tab) = self.active()
            && clean_url(&tab.url).is_some()
        {
            return items_for_target(&ClipTarget {
                url: tab.url,
                title: tab.title,
                active_tab: true,
                browser_bundle_id: tab.browser_bundle_id,
            });
        }
        if triggered || query_has_keyword(text) {
            return vec![hint_item()];
        }
        Vec::new()
    }

    async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if action_id != "clip_markdown" {
            anyhow::bail!("unsupported web-clipper action `{action_id}`");
        }
        let request: ClipPayload =
            serde_json::from_str(payload).map_err(|_| anyhow::anyhow!("invalid clip payload"))?;
        let Some(cleaned) = clean_url(&request.url) else {
            anyhow::bail!("clip target must be an http(s) URL");
        };
        if request.active_tab
            && let Some(bundle) = request.browser_bundle_id.as_deref()
            && let Some(page) = extract_active_tab(bundle, cancel).await
        {
            let title = choose_title(&page.title, &request.title, &page.html);
            let title = (!title.is_empty()).then_some(title);
            return Ok(clipped_outcome(
                title.as_deref(),
                &cleaned.cleaned,
                &page.html,
            ));
        }
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if !fetch_host_allowed(&cleaned.cleaned) {
            return Ok(fallback_outcome(
                &request.title,
                &cleaned.cleaned,
                FetchFail::Private,
            ));
        }
        match fetch_public_page(&cleaned.cleaned, cancel).await {
            Ok(html) => {
                let title = choose_title(&request.title, "", &html);
                let title = (!title.is_empty()).then_some(title);
                Ok(clipped_outcome(title.as_deref(), &cleaned.cleaned, &html))
            }
            Err(FetchError::Cancelled) => anyhow::bail!("cancelled"),
            Err(FetchError::Private) => Ok(fallback_outcome(
                &request.title,
                &cleaned.cleaned,
                FetchFail::Private,
            )),
            Err(FetchError::Unavailable) => Ok(fallback_outcome(
                &request.title,
                &cleaned.cleaned,
                FetchFail::Unavailable,
            )),
        }
    }
}

impl BuiltinPlugin for WebClipperPlugin {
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

/// Parse an `http` or `https` URL and drop known tracking parameters.
pub fn clean_url(raw: &str) -> Option<CleanUrlResult> {
    let original = raw.trim();
    if original.is_empty() {
        return None;
    }
    let mut parsed = Url::parse(original).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    let mut kept = Vec::new();
    let mut removed_params = Vec::new();
    for (key, value) in pairs {
        if is_tracking_param(&key) {
            removed_params.push(key);
        } else {
            kept.push((key, value));
        }
    }
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        parsed.query_pairs_mut().clear().extend_pairs(&kept);
    }
    let cleaned = without_empty_query(parsed);
    Some(CleanUrlResult {
        original: original.to_owned(),
        cleaned,
        removed_params,
    })
}

fn is_tracking_param(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("utm_") {
        return true;
    }
    TRACKING.binary_search(&lower.as_str()).is_ok()
}

fn without_empty_query(mut parsed: Url) -> String {
    if parsed.query().is_some_and(str::is_empty) {
        parsed.set_query(None);
    }
    let text = parsed.to_string();
    text.strip_suffix('?').unwrap_or(&text).to_owned()
}

/// `true` when `raw` is an `http(s)` URL whose host is safe to fetch.
///
/// Loopback, unspecified, private, and link-local addresses are rejected so a
/// pasted URL cannot be turned into a request to the local network.
pub fn fetch_host_allowed(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    match parsed.host() {
        Some(url::Host::Domain(domain)) => !domain_is_blocked(domain),
        Some(url::Host::Ipv4(ip)) => !ipv4_is_blocked(ip),
        Some(url::Host::Ipv6(ip)) => !ipv6_is_blocked(ip),
        None => false,
    }
}

fn domain_is_blocked(domain: &str) -> bool {
    let host = domain.trim_end_matches('.').to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    ipv4_from_dword(&host).is_some_and(ipv4_is_blocked)
}

fn ipv4_from_dword(host: &str) -> Option<Ipv4Addr> {
    if host.is_empty() || host.len() > 10 || !host.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    host.parse::<u32>().ok().map(Ipv4Addr::from)
}

fn ip_is_blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ipv4_is_blocked(ip),
        IpAddr::V6(ip) => ipv6_is_blocked(ip),
    }
}

fn ipv4_is_blocked(ip: Ipv4Addr) -> bool {
    let [first, second, third, _] = ip.octets();
    let shared = first == 100 && (second & 0b1100_0000) == 64;
    let protocol_assignments = first == 192 && second == 0 && third == 0;
    let documentation = (first == 192 && second == 0 && third == 2)
        || (first == 198 && second == 51 && third == 100)
        || (first == 203 && second == 0 && third == 113);
    let benchmarking = first == 198 && (second == 18 || second == 19);
    first == 0
        || shared
        || protocol_assignments
        || documentation
        || benchmarking
        || first >= 224
        || ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
}

fn ipv6_is_blocked(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return true;
    }
    if ip.to_ipv4().is_some_and(ipv4_is_blocked) {
        return true;
    }
    let segments = ip.segments();
    let first = segments[0];
    let ula = (first & 0xfe00) == 0xfc00;
    let link_local = (first & 0xffc0) == 0xfe80;
    let site_local = (first & 0xffc0) == 0xfec0;
    let documentation = first == 0x2001 && segments[1] == 0x0db8;
    ula || link_local || site_local || documentation
}

fn validate_redirect(current: &Url, location: &str) -> Result<Url, FetchError> {
    let location = location.trim();
    if location.is_empty() || location.chars().any(|ch| ch.is_control()) {
        return Err(FetchError::Unavailable);
    }
    let mut next = current
        .join(location)
        .or_else(|_| Url::parse(location))
        .map_err(|_| FetchError::Unavailable)?;
    if !matches!(next.scheme(), "http" | "https") {
        return Err(FetchError::Unavailable);
    }
    let _ = next.set_password(None);
    if !next.username().is_empty() {
        let _ = next.set_username("");
    }
    if !fetch_host_allowed(next.as_str()) {
        return Err(FetchError::Private);
    }
    Ok(next)
}

struct ClipTarget {
    url: String,
    title: String,
    active_tab: bool,
    browser_bundle_id: Option<String>,
}

fn items_for_target(target: &ClipTarget) -> Vec<SearchItem> {
    let Some(cleaned) = clean_url(&target.url) else {
        return vec![rejected_url_item(&target.url)];
    };
    let title = display_title(&target.title, &cleaned.cleaned);
    let markdown = format!("[{title}]({})", cleaned.cleaned);
    let removed = cleaned.removed_params.len();
    let badge = if removed == 0 {
        "Clean".to_owned()
    } else {
        format!("-{removed} trackers")
    };
    let preview = if cleaned.removed_params.is_empty() {
        "No tracking parameters.".to_owned()
    } else {
        format!("Removed {}", cleaned.removed_params.join(", "))
    };
    let payload = ClipPayload {
        url: cleaned.cleaned.clone(),
        title: title.clone(),
        active_tab: target.active_tab,
        browser_bundle_id: target.browser_bundle_id.clone(),
    };
    let payload = serde_json::to_string(&payload).unwrap_or_default();
    let clip_subtitle = if target.active_tab {
        "Read the active browser tab and copy Markdown"
    } else {
        "Fetch the page and copy Markdown"
    };
    vec![
        item(
            "clean-url",
            "Copy Clean URL",
            cleaned.cleaned.clone(),
            &badge,
            2_400,
            ItemAction::CopyText {
                text: cleaned.cleaned,
            },
            Some(preview),
        ),
        item(
            "markdown-link",
            "Copy Markdown Link",
            markdown.clone(),
            "MD Link",
            2_300,
            ItemAction::CopyText { text: markdown },
            None,
        ),
        item(
            "clip-page",
            "Clip Page as Markdown",
            clip_subtitle.to_owned(),
            "Clip",
            2_200,
            ItemAction::ExecutePlugin {
                plugin_id: META.id.to_owned(),
                action_id: "clip_markdown".to_owned(),
                payload,
            },
            None,
        ),
    ]
}

fn item(
    id: &str,
    title: &str,
    subtitle: String,
    badge: &str,
    score: i64,
    primary: ItemAction,
    preview: Option<String>,
) -> SearchItem {
    util::draft_item(ItemDraft {
        id: format!("web-clipper:{id}"),
        title: title.to_owned(),
        subtitle,
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: preview,
        badge: Some(badge.to_owned()),
        score,
        primary,
        secondary: Vec::new(),
    })
}

fn hint_item() -> SearchItem {
    item(
        "hint",
        "Clip a page or clean a URL",
        "Focus a browser tab, or type an http(s) URL".to_owned(),
        "Clip",
        1_200,
        ItemAction::CompleteQuery {
            query: "clip ".to_owned(),
        },
        Some("Strips tracking parameters, copies a Markdown link, or clips the page.".to_owned()),
    )
}

fn rejected_url_item(url: &str) -> SearchItem {
    item(
        "rejected",
        "Only http and https URLs can be cleaned",
        util::truncate_chars(url, 180),
        "Blocked",
        1_000,
        ItemAction::CompleteQuery {
            query: "clip ".to_owned(),
        },
        Some("file, javascript, and other schemes are blocked.".to_owned()),
    )
}

fn display_title(title: &str, cleaned_url: &str) -> String {
    let collapsed = collapse_ws(title.trim());
    if !collapsed.is_empty() {
        return collapsed;
    }
    Url::parse(cleaned_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| "Link".to_owned())
}

fn query_has_keyword(query: &str) -> bool {
    let normalized = normalize_query(query);
    KEYWORDS.iter().any(|keyword| normalized.contains(keyword))
}

fn url_has_tracker(text: &str) -> bool {
    clean_url(text).is_some_and(|result| !result.removed_params.is_empty())
}

fn normalize_query(query: &str) -> String {
    let mut out = String::new();
    let mut pending = false;
    for ch in query.trim().chars() {
        if ch.is_whitespace() {
            pending = true;
            continue;
        }
        if pending && !out.is_empty() {
            out.push(' ');
        }
        pending = false;
        for lower in ch.to_lowercase() {
            out.push(lower);
        }
    }
    out
}

fn scheme_token(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if has_scheme(trimmed) {
        return Some(trimmed);
    }
    trimmed
        .split_whitespace()
        .map(trim_wrappers)
        .find(|token| has_scheme(token))
}

fn trim_wrappers(token: &str) -> &str {
    token.trim_matches(|ch: char| matches!(ch, '"' | '\'' | '<' | '>' | '(' | ')' | ','))
}

fn has_scheme(text: &str) -> bool {
    starts_with_ignore_ascii(text, "https://")
        || starts_with_ignore_ascii(text, "http://")
        || starts_with_ignore_ascii(text, "file:")
        || starts_with_ignore_ascii(text, "javascript:")
        || starts_with_ignore_ascii(text, "ftp:")
}

fn starts_with_ignore_ascii(text: &str, prefix: &str) -> bool {
    let bytes = text.as_bytes();
    let prefix = prefix.as_bytes();
    bytes.len() >= prefix.len() && bytes[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn clipped_outcome(title: Option<&str>, cleaned_url: &str, html: &str) -> PluginActionOutcome {
    let markdown = html_to_markdown(cap_html(html), title, Some(cleaned_url));
    let chars = markdown.chars().count();
    PluginActionOutcome {
        close_launcher: true,
        toast: Some(format!("Clipped page as Markdown ({chars} chars)")),
        copy_text: Some(markdown),
        ..PluginActionOutcome::default()
    }
}

fn fallback_outcome(title: &str, cleaned_url: &str, reason: FetchFail) -> PluginActionOutcome {
    let link = format!("[{}]({cleaned_url})", display_title(title, cleaned_url));
    let toast = match reason {
        FetchFail::Private => {
            "Refused to fetch a private or local address. Copied a Markdown link instead."
        }
        FetchFail::Unavailable => {
            "Could not fetch the page (offline or unavailable). Copied a Markdown link instead."
        }
    };
    PluginActionOutcome {
        close_launcher: true,
        toast: Some(toast.to_owned()),
        copy_text: Some(link),
        ..PluginActionOutcome::default()
    }
}

fn choose_title(primary: &str, fallback: &str, html: &str) -> String {
    let primary = collapse_ws(primary.trim());
    if !primary.is_empty() {
        return primary;
    }
    let fallback = collapse_ws(fallback.trim());
    if !fallback.is_empty() {
        return fallback;
    }
    extract_title(html).unwrap_or_default()
}

fn browser_target(bundle_id: &str) -> Option<(&'static str, BrowserKind)> {
    const BROWSERS: &[(&str, &str, BrowserKind)] = &[
        ("com.google.Chrome", "Google Chrome", BrowserKind::Chromium),
        ("company.thebrowser.Browser", "Arc", BrowserKind::Chromium),
        ("com.brave.Browser", "Brave Browser", BrowserKind::Chromium),
        (
            "com.microsoft.edgemac",
            "Microsoft Edge",
            BrowserKind::Chromium,
        ),
        ("com.vivaldi.Vivaldi", "Vivaldi", BrowserKind::Chromium),
        ("com.apple.Safari", "Safari", BrowserKind::Safari),
    ];
    BROWSERS
        .iter()
        .find(|(id, _, _)| id.eq_ignore_ascii_case(bundle_id))
        .map(|(_, name, kind)| (*name, *kind))
}

/// AppleScript that reads the front tab. The script never includes the target URL.
fn browser_extract_script(bundle_id: &str) -> Option<String> {
    let (app_name, kind) = browser_target(bundle_id)?;
    let script = match kind {
        BrowserKind::Chromium => format!(
            "tell application \"{app_name}\"\n\
             if (count of windows) is 0 then return \"\"\n\
             tell active tab of front window\n\
             return execute javascript \"{EXTRACT_JS}\"\n\
             end tell\n\
             end tell\n"
        ),
        BrowserKind::Safari => format!(
            "tell application \"Safari\"\n\
             if (count of windows) is 0 then return \"\"\n\
             return do JavaScript \"{EXTRACT_JS}\" in current tab of front window\n\
             end tell\n"
        ),
    };
    Some(script)
}

async fn extract_active_tab(bundle_id: &str, cancel: &CancellationToken) -> Option<ExtractedPage> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let script = browser_extract_script(bundle_id)?;
    util::blocking(cancel, move || {
        let output = run_osascript_bounded(&script)?;
        let page = split_extraction(&output);
        if page.html.trim().is_empty() {
            None
        } else {
            Some(page)
        }
    })
    .await
    .flatten()
}

fn split_extraction(raw: &str) -> ExtractedPage {
    match raw.split_once(FIELD_SEP) {
        Some((title, html)) => ExtractedPage {
            title: title.trim().to_owned(),
            html: html.to_owned(),
        },
        None => ExtractedPage {
            title: String::new(),
            html: raw.to_owned(),
        },
    }
}

fn run_osascript_bounded(script: &str) -> Option<String> {
    use std::process::{Command, Stdio};
    use std::thread;

    let mut child = Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let mut stderr = child.stderr.take()?;
    let stdout_handle = thread::spawn(move || read_capped(&mut stdout, MAX_HTML_BYTES));
    let stderr_handle = thread::spawn(move || read_capped(&mut stderr, 16 * 1024));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= APPLESCRIPT_BUDGET => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stdout = stdout_handle.join().unwrap_or_default();
    let _stderr = stderr_handle.join().unwrap_or_default();
    if !status?.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&stdout);
    let text = text.trim_end_matches(['\r', '\n']);
    (!text.is_empty()).then(|| text.to_owned())
}

fn read_capped(pipe: &mut impl std::io::Read, max: usize) -> Vec<u8> {
    let mut buf = [0_u8; 8_192];
    let mut out = Vec::new();
    loop {
        if out.len() >= max {
            break;
        }
        let want = (max - out.len()).min(buf.len());
        match pipe.read(&mut buf[..want]) {
            Ok(0) | Err(_) => break,
            Ok(read) => out.extend_from_slice(&buf[..read]),
        }
    }
    out
}

fn fetch_url(cleaned: &str) -> Option<String> {
    if !fetch_host_allowed(cleaned)
        || cleaned
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let mut parsed = Url::parse(cleaned).ok()?;
    if parsed.password().is_some() {
        parsed.set_password(None).ok()?;
    }
    if !parsed.username().is_empty() {
        parsed.set_username("").ok()?;
    }
    let text = parsed.to_string();
    fetch_host_allowed(&text).then_some(text)
}

const MAX_REDIRECTS: usize = 5;
const FETCH_TIMEOUT: Duration = Duration::from_secs(8);

struct PinnedHop {
    host: String,
    addr: SocketAddr,
}

async fn fetch_public_page(
    cleaned: &str,
    cancel: &CancellationToken,
) -> Result<String, FetchError> {
    if cancel.is_cancelled() {
        return Err(FetchError::Cancelled);
    }
    let Some(url) = fetch_url(cleaned) else {
        return Err(FetchError::Unavailable);
    };
    let mut current = Url::parse(&url).map_err(|_| FetchError::Unavailable)?;
    for hop in 0..=MAX_REDIRECTS {
        if cancel.is_cancelled() {
            return Err(FetchError::Cancelled);
        }
        let pinned = pin_hop(&current, cancel).await?;
        let response = send_pinned(&current, &pinned, cancel).await?;
        let status = response.status();
        if status.is_redirection() {
            if hop == MAX_REDIRECTS {
                return Err(FetchError::Unavailable);
            }
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or(FetchError::Unavailable)?;
            current = validate_redirect(&current, location)?;
            continue;
        }
        if !status.is_success() {
            return Err(FetchError::Unavailable);
        }
        return read_bounded_body(response, cancel).await;
    }
    Err(FetchError::Unavailable)
}

async fn pin_hop(url: &Url, cancel: &CancellationToken) -> Result<PinnedHop, FetchError> {
    if !matches!(url.scheme(), "http" | "https") || !fetch_host_allowed(url.as_str()) {
        return Err(FetchError::Private);
    }
    let host = url
        .host_str()
        .ok_or(FetchError::Unavailable)?
        .trim_end_matches('.')
        .to_owned();
    if host.is_empty() {
        return Err(FetchError::Unavailable);
    }
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs: Vec<SocketAddr> = {
        let lookup = tokio::net::lookup_host((host.as_str(), port));
        tokio::pin!(lookup);
        let addrs = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(FetchError::Cancelled),
            result = &mut lookup => result.map_err(|_| FetchError::Unavailable)?,
        };
        addrs.collect()
    };
    if addrs.is_empty() || addrs.iter().any(|addr| ip_is_blocked(addr.ip())) {
        return Err(FetchError::Private);
    }
    Ok(PinnedHop {
        host,
        addr: addrs[0],
    })
}

async fn send_pinned(
    url: &Url,
    pinned: &PinnedHop,
    cancel: &CancellationToken,
) -> Result<reqwest::Response, FetchError> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(FETCH_TIMEOUT)
        .connect_timeout(FETCH_TIMEOUT)
        .no_proxy()
        .user_agent("spark-web-clipper")
        .resolve(&pinned.host, pinned.addr)
        .build()
        .map_err(|_| FetchError::Unavailable)?;
    let pending = client.get(url.clone()).send();
    tokio::pin!(pending);
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(FetchError::Cancelled),
        result = &mut pending => result.map_err(|_| FetchError::Unavailable),
    }
}

async fn read_bounded_body(
    mut response: reqwest::Response,
    cancel: &CancellationToken,
) -> Result<String, FetchError> {
    if response
        .content_length()
        .is_some_and(|len| len > MAX_HTML_BYTES as u64)
    {
        return Err(FetchError::Unavailable);
    }
    let mut body = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err(FetchError::Cancelled);
        }
        let pending = response.chunk();
        tokio::pin!(pending);
        let chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(FetchError::Cancelled),
            result = &mut pending => result.map_err(|_| FetchError::Unavailable)?,
        };
        let Some(chunk) = chunk else {
            break;
        };
        if body.len().saturating_add(chunk.len()) > MAX_HTML_BYTES {
            return Err(FetchError::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    if body.is_empty() {
        return Err(FetchError::Unavailable);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Convert a fragment of HTML into Markdown, with an optional title and source line.
pub fn html_to_markdown(html: &str, title: Option<&str>, url: Option<&str>) -> String {
    let body = render_blocks(&parse_fragment(html));
    let mut header = String::new();
    if let Some(title) = title.map(str::trim).filter(|value| !value.is_empty()) {
        header.push_str("# ");
        header.push_str(&collapse_ws(title));
        header.push_str("\n\n");
    }
    if let Some(source) = url.and_then(source_url) {
        header.push_str("> Source: ");
        header.push_str(&source);
        header.push_str("\n\n");
    }
    if header.is_empty() {
        body
    } else if body.is_empty() {
        header.trim_end().to_owned()
    } else {
        let mut out = header;
        out.push_str(&body);
        out
    }
}

fn source_url(url: &str) -> Option<String> {
    clean_url(url).map(|result| result.cleaned)
}

fn cap_html(html: &str) -> &str {
    if html.len() <= MAX_HTML_BYTES {
        return html;
    }
    let mut end = MAX_HTML_BYTES;
    while end > 0 && !html.is_char_boundary(end) {
        end -= 1;
    }
    &html[..end]
}

fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let lower_after = &lower[start..];
    let gt = lower_after.find('>')?;
    if lower_after[..gt].contains('/') {
        return None;
    }
    let content = &html[start + gt + 1..];
    let lower_content = &lower_after[gt + 1..];
    let end = lower_content.find("</title>")?;
    let text = collapse_ws(&decode_entities(&content[..end]));
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[derive(Debug)]
enum Node {
    Text(String),
    Element {
        name: String,
        attrs: Vec<(String, String)>,
        children: Vec<Node>,
    },
}

enum RawTag {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    End(String),
}

struct OpenElement {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<Node>,
}

fn parse_fragment(html: &str) -> Vec<Node> {
    let mut roots = Vec::new();
    let mut stack: Vec<OpenElement> = Vec::new();
    let mut skip_name: Option<String> = None;
    let mut skip_depth = 0_usize;
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with("<!--") {
            match rest.find("-->") {
                Some(index) => {
                    rest = &rest[index + 3..];
                    continue;
                }
                None => break,
            }
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            match rest.find('>') {
                Some(index) => {
                    rest = &rest[index + 1..];
                    continue;
                }
                None => break,
            }
        }
        if rest.starts_with('<') {
            if let Some((tag, next)) = parse_tag(rest) {
                apply_tag(tag, &mut roots, &mut stack, &mut skip_name, &mut skip_depth);
                rest = &rest[next..];
                continue;
            }
            if skip_depth == 0 {
                push_text("<", &mut roots, &mut stack);
            }
            rest = &rest[1..];
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        if skip_depth == 0 {
            push_text(&rest[..end], &mut roots, &mut stack);
        }
        rest = &rest[end..];
    }
    while let Some(open) = stack.pop() {
        push_node(element_node(open), &mut roots, &mut stack);
    }
    roots
}

fn apply_tag(
    tag: RawTag,
    roots: &mut Vec<Node>,
    stack: &mut Vec<OpenElement>,
    skip_name: &mut Option<String>,
    skip_depth: &mut usize,
) {
    match tag {
        RawTag::End(name) => {
            if *skip_depth > 0 {
                if skip_name.as_deref() == Some(name.as_str()) {
                    *skip_depth -= 1;
                    if *skip_depth == 0 {
                        *skip_name = None;
                    }
                }
                return;
            }
            close_until(&name, roots, stack);
        }
        RawTag::Start {
            name,
            attrs,
            self_closing,
        } => {
            if *skip_depth > 0 {
                if skip_name.as_deref() == Some(name.as_str()) {
                    *skip_depth += 1;
                }
                return;
            }
            let void = self_closing || is_void(&name);
            if is_dropped(&name) {
                if !void {
                    *skip_depth = 1;
                    *skip_name = Some(name);
                }
                return;
            }
            if void {
                push_node(
                    Node::Element {
                        name,
                        attrs,
                        children: Vec::new(),
                    },
                    roots,
                    stack,
                );
            } else {
                stack.push(OpenElement {
                    name,
                    attrs,
                    children: Vec::new(),
                });
            }
        }
    }
}

fn close_until(name: &str, roots: &mut Vec<Node>, stack: &mut Vec<OpenElement>) {
    let Some(pos) = stack.iter().rposition(|element| element.name == name) else {
        return;
    };
    while stack.len() > pos {
        let Some(open) = stack.pop() else {
            break;
        };
        push_node(element_node(open), roots, stack);
    }
}

fn element_node(open: OpenElement) -> Node {
    Node::Element {
        name: open.name,
        attrs: open.attrs,
        children: open.children,
    }
}

fn push_text(text: &str, roots: &mut Vec<Node>, stack: &mut [OpenElement]) {
    if text.is_empty() {
        return;
    }
    push_node(Node::Text(text.to_owned()), roots, stack);
}

fn push_node(node: Node, roots: &mut Vec<Node>, stack: &mut [OpenElement]) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else {
        roots.push(node);
    }
}

fn parse_tag(input: &str) -> Option<(RawTag, usize)> {
    let bytes = input.as_bytes();
    if !input.starts_with('<') {
        return None;
    }
    let mut index = 1;
    if bytes.get(index) == Some(&b'/') {
        index += 1;
        let name = read_name(input, &mut index)?;
        let end = skip_until_gt(input, index)?;
        return Some((RawTag::End(name), end));
    }
    let name = read_name(input, &mut index)?;
    let mut attrs = Vec::new();
    let mut self_closing = false;
    loop {
        index = skip_ws(input, index);
        match bytes.get(index)? {
            b'>' => {
                index += 1;
                break;
            }
            b'/' => {
                self_closing = true;
                index += 1;
            }
            byte if byte.is_ascii_alphabetic() => {
                let (key, value, next) = read_attr(input, index)?;
                attrs.push((key, value));
                index = next;
            }
            _ => return None,
        }
    }
    Some((
        RawTag::Start {
            name,
            attrs,
            self_closing,
        },
        index,
    ))
}

fn read_name(input: &str, index: &mut usize) -> Option<String> {
    let bytes = input.as_bytes();
    if *index >= bytes.len() || !bytes[*index].is_ascii_alphabetic() {
        return None;
    }
    let start = *index;
    *index += 1;
    while *index < bytes.len() && is_name_byte(bytes[*index]) {
        *index += 1;
    }
    Some(input[start..*index].to_ascii_lowercase())
}

fn is_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b':' | b'_')
}

fn read_attr(input: &str, mut index: usize) -> Option<(String, String, usize)> {
    let key = read_name(input, &mut index)?;
    let bytes = input.as_bytes();
    index = skip_ws(input, index);
    if bytes.get(index) != Some(&b'=') {
        return Some((key, String::new(), index));
    }
    index += 1;
    index = skip_ws(input, index);
    let (value, next) = match bytes.get(index)? {
        b'"' => read_quoted(input, index + 1, b'"')?,
        b'\'' => read_quoted(input, index + 1, b'\'')?,
        _ => read_unquoted(input, index)?,
    };
    Some((key, value, next))
}

fn read_quoted(input: &str, mut index: usize, quote: u8) -> Option<(String, usize)> {
    let bytes = input.as_bytes();
    let start = index;
    while index < bytes.len() && bytes[index] != quote {
        index += 1;
    }
    if index >= bytes.len() {
        return None;
    }
    Some((input[start..index].to_owned(), index + 1))
}

fn read_unquoted(input: &str, mut index: usize) -> Option<(String, usize)> {
    let bytes = input.as_bytes();
    let start = index;
    while index < bytes.len()
        && !matches!(
            bytes[index],
            b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r' | 0x0c
        )
    {
        index += 1;
    }
    if start == index {
        return None;
    }
    Some((input[start..index].to_owned(), index))
}

fn skip_ws(input: &str, mut index: usize) -> usize {
    let bytes = input.as_bytes();
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index
}

fn skip_until_gt(input: &str, mut index: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    while index < bytes.len() && bytes[index] != b'>' {
        index += 1;
    }
    (index < bytes.len()).then_some(index + 1)
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn is_dropped(name: &str) -> bool {
    matches!(
        name,
        "script" | "style" | "noscript" | "svg" | "nav" | "footer" | "aside" | "head"
    )
}

fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "figure"
            | "ul"
            | "ol"
            | "li"
            | "pre"
            | "blockquote"
            | "table"
            | "thead"
            | "tbody"
            | "tr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
    )
}

fn render_blocks(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        render_block(node, &mut out, 0);
    }
    finalize_markdown(&out)
}

fn render_block(node: &Node, out: &mut String, depth: usize) {
    if depth > MAX_DOM_DEPTH {
        return;
    }
    match node {
        Node::Text(text) => push_paragraph(out, &render_text_fragment(text)),
        Node::Element {
            name,
            attrs,
            children,
        } => render_element(name, attrs, children, out, depth),
    }
}

fn render_element(
    name: &str,
    attrs: &[(String, String)],
    children: &[Node],
    out: &mut String,
    depth: usize,
) {
    if let Some(level) = heading_level(name) {
        let inner = render_inlines(children, depth + 1);
        push_paragraph(out, &format!("{} {inner}", "#".repeat(level)));
        return;
    }
    match name {
        "p" | "div" | "section" | "article" | "main" | "header" | "figure" | "hgroup" => {
            if contains_block(children) {
                for child in children {
                    render_block(child, out, depth + 1);
                }
            } else {
                push_paragraph(out, &render_inlines(children, depth + 1));
            }
        }
        "ul" | "ol" => render_list(children, out, depth),
        "li" => {
            let text = list_item_text(children, depth);
            if !text.is_empty() {
                ensure_separated(out);
                out.push_str("- ");
                out.push_str(&text);
                out.push_str("\n\n");
            }
        }
        "pre" => render_pre(children, out),
        "blockquote" => render_quote(children, out, depth),
        "br" | "hr" => {
            ensure_separated(out);
            if name == "hr" {
                out.push_str("---\n\n");
            }
        }
        "code" => {
            let mut inline = String::new();
            append_code(&mut inline, children);
            push_paragraph(out, &inline);
        }
        "a" => {
            let mut inline = String::new();
            append_link(&mut inline, attrs, children, depth);
            push_paragraph(out, &inline);
        }
        _ => {
            if contains_block(children) {
                for child in children {
                    render_block(child, out, depth + 1);
                }
            } else {
                push_paragraph(out, &render_inlines(children, depth + 1));
            }
        }
    }
}

fn render_list(children: &[Node], out: &mut String, depth: usize) {
    let mut items = Vec::new();
    for child in children {
        if let Node::Element { name, children, .. } = child
            && name == "li"
        {
            let text = list_item_text(children, depth);
            if !text.is_empty() {
                items.push(text);
            }
        }
    }
    if items.is_empty() {
        return;
    }
    ensure_separated(out);
    for item in items {
        out.push_str("- ");
        out.push_str(&item);
        out.push('\n');
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn list_item_text(children: &[Node], depth: usize) -> String {
    if contains_block(children) {
        let mut buf = String::new();
        for child in children {
            render_block(child, &mut buf, depth + 1);
        }
        buf.trim()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        render_inlines(children, depth + 1).trim().to_owned()
    }
}

fn render_pre(children: &[Node], out: &mut String) {
    let raw = render_raw_text(children);
    let raw = raw.trim_matches('\n');
    ensure_separated(out);
    out.push_str("```\n");
    out.push_str(raw);
    if !raw.is_empty() && !raw.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("```\n\n");
}

fn render_quote(children: &[Node], out: &mut String, depth: usize) {
    let inner = if contains_block(children) {
        let mut buf = String::new();
        for child in children {
            render_block(child, &mut buf, depth + 1);
        }
        finalize_markdown(&buf)
    } else {
        render_inlines(children, depth + 1).trim().to_owned()
    };
    if inner.is_empty() {
        return;
    }
    ensure_separated(out);
    for line in inner.lines() {
        let line = line.trim();
        if line.is_empty() {
            out.push_str(">\n");
        } else {
            out.push_str("> ");
            out.push_str(line);
            out.push('\n');
        }
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn render_inlines(nodes: &[Node], depth: usize) -> String {
    let mut out = String::new();
    if depth > MAX_DOM_DEPTH {
        return out;
    }
    for node in nodes {
        match node {
            Node::Text(text) => append_inline(&mut out, text),
            Node::Element {
                name,
                attrs,
                children,
            } => append_inline_element(&mut out, name, attrs, children, depth),
        }
    }
    out
}

fn append_inline_element(
    out: &mut String,
    name: &str,
    attrs: &[(String, String)],
    children: &[Node],
    depth: usize,
) {
    match name {
        "br" => out.push_str("\n\n"),
        "code" => append_code(out, children),
        "a" => append_link(out, attrs, children, depth),
        "pre" => out.push_str(&render_raw_text(children)),
        _ => out.push_str(&render_inlines(children, depth + 1)),
    }
}

fn append_code(out: &mut String, children: &[Node]) {
    let inner = render_raw_text(children).replace('\n', " ");
    let inner = collapse_ws(inner.trim());
    if inner.is_empty() {
        return;
    }
    let fence = if inner.contains('`') { "``" } else { "`" };
    out.push_str(fence);
    if inner.starts_with('`') || inner.ends_with('`') {
        out.push(' ');
        out.push_str(&inner);
        out.push(' ');
    } else {
        out.push_str(&inner);
    }
    out.push_str(fence);
}

fn append_link(out: &mut String, attrs: &[(String, String)], children: &[Node], depth: usize) {
    let text = render_inlines(children, depth + 1);
    let text = text.trim();
    let href = attr(attrs, "href").map(|value| decode_entities(value).trim().to_owned());
    let Some(href) = href.filter(|value| !value.is_empty()) else {
        out.push_str(text);
        return;
    };
    if is_javascript_href(&href) {
        out.push_str(text);
        return;
    }
    let label = if text.is_empty() { href.as_str() } else { text };
    out.push('[');
    out.push_str(label);
    out.push_str("](");
    out.push_str(&href);
    out.push(')');
}

fn render_raw_text(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(&decode_entities(text)),
            Node::Element { children, .. } => out.push_str(&render_raw_text(children)),
        }
    }
    out
}

fn render_text_fragment(text: &str) -> String {
    normalize_inline(text).trim().to_owned()
}

fn append_inline(out: &mut String, raw: &str) {
    let normalized = normalize_inline(raw);
    if normalized.is_empty() {
        return;
    }
    let text = if out.is_empty() || out.ends_with(' ') || out.ends_with('\n') || out.ends_with('[')
    {
        normalized.trim_start_matches(' ')
    } else {
        normalized.as_str()
    };
    if text.is_empty() {
        return;
    }
    out.push_str(text);
}

fn normalize_inline(raw: &str) -> String {
    let decoded = decode_entities(raw);
    let has_leading = decoded.chars().next().is_some_and(char::is_whitespace);
    let has_trailing = decoded.chars().next_back().is_some_and(char::is_whitespace);
    let collapsed = collapse_ws(&decoded);
    if collapsed.is_empty() {
        return if has_leading || has_trailing {
            " ".to_owned()
        } else {
            String::new()
        };
    }
    let mut out = String::new();
    if has_leading {
        out.push(' ');
    }
    out.push_str(&collapsed);
    if has_trailing {
        out.push(' ');
    }
    out
}

fn push_paragraph(out: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    ensure_separated(out);
    out.push_str(text);
    out.push_str("\n\n");
}

fn ensure_separated(out: &mut String) {
    if out.is_empty() {
        return;
    }
    if !out.ends_with('\n') {
        out.push_str("\n\n");
    } else if !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn heading_level(name: &str) -> Option<usize> {
    let rest = name.strip_prefix('h')?;
    let level = rest.parse::<usize>().ok()?;
    (1..=6).contains(&level).then_some(level)
}

fn contains_block(nodes: &[Node]) -> bool {
    let mut stack: Vec<&Node> = nodes.iter().collect();
    let mut seen = 0_usize;
    while let Some(node) = stack.pop() {
        seen += 1;
        if seen > 10_000 {
            return true;
        }
        if let Node::Element { name, children, .. } = node {
            if is_block_tag(name) {
                return true;
            }
            stack.extend(children.iter());
        }
    }
    false
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn is_javascript_href(href: &str) -> bool {
    href.trim()
        .trim_start_matches(|ch: char| ch.is_control())
        .to_ascii_lowercase()
        .starts_with("javascript:")
}

fn finalize_markdown(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len());
    let mut newlines = 0_usize;
    for ch in text.chars() {
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            newlines += 1;
            if newlines <= 2 {
                collapsed.push('\n');
            }
        } else {
            newlines = 0;
            collapsed.push(ch);
        }
    }
    collapsed.trim().to_owned()
}

fn collapse_ws(text: &str) -> String {
    let mut out = String::new();
    let mut pending = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            pending = true;
            continue;
        }
        if pending && !out.is_empty() {
            out.push(' ');
        }
        pending = false;
        out.push(ch);
    }
    out
}

fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        if let Some((ch, size)) = decode_entity(rest) {
            out.push(ch);
            rest = &rest[size..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(input: &str) -> Option<(char, usize)> {
    if let Some(rest) = input.strip_prefix("&#") {
        return decode_numeric(rest).map(|(ch, size)| (ch, size + 2));
    }
    const NAMED: &[(&str, char)] = &[
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
        ("&nbsp;", ' '),
    ];
    NAMED.iter().find_map(|(name, ch)| {
        (input.len() >= name.len() && input[..name.len()].eq_ignore_ascii_case(name))
            .then_some((*ch, name.len()))
    })
}

fn decode_numeric(rest: &str) -> Option<(char, usize)> {
    let hex = rest.starts_with(['x', 'X']);
    let digits = if hex { &rest[1..] } else { rest };
    let mut len = 0_usize;
    for ch in digits.chars() {
        let ok = if hex {
            ch.is_ascii_hexdigit()
        } else {
            ch.is_ascii_digit()
        };
        if !ok {
            break;
        }
        len += ch.len_utf8();
        if len > 6 {
            return None;
        }
    }
    if len == 0 || !digits[len..].starts_with(';') {
        return None;
    }
    let code = if hex {
        u32::from_str_radix(&digits[..len], 16).ok()?
    } else {
        digits[..len].parse::<u32>().ok()?
    };
    let mut ch = char::from_u32(code)?;
    if ch == '\u{00a0}' {
        ch = ' ';
    }
    let size = usize::from(hex) + len + 1;
    Some((ch, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::BuiltinPlugin;

    fn triggered(terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                "clip".to_owned()
            } else {
                format!("clip {terms}")
            },
            trigger: Some("clip".to_owned()),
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

    fn copy_text(action: &ItemAction) -> &str {
        match action {
            ItemAction::CopyText { text } => text,
            other => panic!("expected copy, got {other:?}"),
        }
    }

    #[test]
    fn meta_describes_the_web_clipper() {
        assert_eq!(META.id, "web-clipper");
        assert_eq!(META.name, "Web Clipper");
        assert_eq!(
            META.description,
            "Strip tracking params and clip active browser tabs as Markdown"
        );
        assert_eq!(META.trigger, "clip");
        assert_eq!(META.icon_key, "globe");
        assert_eq!(META.accent_hex, "#10B981");
        assert_eq!(META.category, "Web");
        assert_eq!(META.placeholder, "Clean URL or clip active tab as Markdown");
        assert_eq!(META.debounce_ms, 40);
    }

    #[test]
    fn clean_url_strips_trackers_and_drops_empty_query() {
        let cleaned = clean_url(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&utm_source=share&UTM_MEDIUM=email&fbclid=abc&si=xyz&t=43s#t",
        )
        .unwrap();
        assert_eq!(
            cleaned.cleaned,
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=43s#t"
        );
        assert!(
            cleaned
                .removed_params
                .iter()
                .any(|name| name.eq_ignore_ascii_case("utm_source"))
        );
        assert!(
            cleaned
                .removed_params
                .iter()
                .any(|name| name.eq_ignore_ascii_case("utm_medium"))
        );
        assert!(cleaned.removed_params.iter().any(|name| name == "fbclid"));
        assert!(cleaned.removed_params.iter().any(|name| name == "si"));
        let bare = clean_url(
            "https://example.com/a?utm_source=x&spm=1&vd_source=aa&spm_id_from=3#section",
        )
        .unwrap();
        assert_eq!(bare.cleaned, "https://example.com/a#section");
        assert_eq!(
            bare.removed_params,
            vec![
                "utm_source".to_owned(),
                "spm".to_owned(),
                "vd_source".to_owned(),
                "spm_id_from".to_owned(),
            ]
        );
        assert!(!bare.cleaned.ends_with('?'));
    }

    #[test]
    fn clean_url_preserves_content_params_and_round_trips_clean_urls() {
        let kept = clean_url(
            "https://www.bilibili.com/video/BV1xx?p=2&vd_source=aaa&from_spmid=333.1&mid=9&id=3&feature=share&from=search",
        )
        .unwrap();
        assert_eq!(
            kept.cleaned,
            "https://www.bilibili.com/video/BV1xx?p=2&mid=9&id=3&feature=share&from=search"
        );
        assert_eq!(
            kept.removed_params,
            vec!["vd_source".to_owned(), "from_spmid".to_owned()]
        );

        let search =
            clean_url("https://example.com/search?q=rust+lang&page=2&gclid=1&lang=en").unwrap();
        assert_eq!(
            search.cleaned,
            "https://example.com/search?q=rust+lang&page=2&lang=en"
        );
        assert_eq!(search.removed_params, vec!["gclid".to_owned()]);

        let clean = clean_url("https://example.com/search?q=rust&t=10&page=2").unwrap();
        assert!(clean.removed_params.is_empty());
        assert_eq!(
            clean.cleaned,
            "https://example.com/search?q=rust&t=10&page=2"
        );
        assert_eq!(
            clean.original,
            "https://example.com/search?q=rust&t=10&page=2"
        );
    }

    #[test]
    fn clean_url_rejects_non_http_schemes() {
        assert!(clean_url("javascript:alert(1)").is_none());
        assert!(clean_url("javascript:alert(1)?utm_source=x").is_none());
        assert!(clean_url("file:///etc/passwd?utm_source=x").is_none());
        assert!(clean_url("ftp://example.com/a?utm_source=x").is_none());
        assert!(clean_url("not a url").is_none());
        assert!(clean_url("   ").is_none());
    }

    #[test]
    fn html_to_markdown_renders_headings_paragraphs_divs_and_lists() {
        let md = html_to_markdown(
            "<h1>Hello</h1><p>Alpha</p><h3>Sub</h3><div>A</div><div>B<br>C</div><ul><li>One</li><li>Two</li></ul>",
            None,
            None,
        );
        assert_eq!(
            md,
            "# Hello\n\nAlpha\n\n### Sub\n\nA\n\nB\n\nC\n\n- One\n- Two"
        );
    }

    #[test]
    fn html_to_markdown_formats_links_code_quotes_and_source_header() {
        let html = "<p>See <a href=\"https://example.com/docs\">docs</a> and <code>foo</code></p>\
                    <pre><code>let x = 1;</code></pre><blockquote><p>Quoted</p></blockquote>";
        let md = html_to_markdown(
            html,
            Some("Title"),
            Some("https://example.com/a?utm_source=x&v=1"),
        );
        assert!(md.starts_with("# Title\n\n> Source: https://example.com/a?v=1\n\n"));
        assert!(md.contains("See [docs](https://example.com/docs) and `foo`"));
        assert!(md.contains("```\nlet x = 1;\n```"));
        assert!(md.contains("> Quoted"));
    }

    #[test]
    fn html_to_markdown_strips_noise_decodes_entities_and_skips_javascript() {
        let html = "<nav>Hide</nav><style>.x{}</style><script>secret()</script><aside>Side</aside>\
                    <footer>Foot</footer><noscript>No</noscript><svg><text>icon</text></svg>\
                    <p>A &amp; B &lt;tag&gt; &quot;q&quot; &#39;s&nbsp;t &#x41;</p>\
                    <p><a href=\"javascript:alert(1)\">Click</a> <a href=\"JaVaScRiPt:void(0)\">Nope</a> \
                    <a href=\"https://example.com/x\">Go</a></p>";
        let md = html_to_markdown(html, None, None);
        assert_eq!(
            md,
            "A & B <tag> \"q\" 's t A\n\nClick Nope [Go](https://example.com/x)"
        );
        assert!(!md.to_ascii_lowercase().contains("secret"));
        assert!(!md.contains("Hide"));
        assert!(!md.contains("Side"));
        assert!(!md.contains("Foot"));
        assert!(!md.contains("icon"));
        assert!(!md.to_ascii_lowercase().contains("javascript"));
    }

    #[test]
    fn fetch_host_allowed_blocks_ssrf_targets_and_allows_public_hosts() {
        assert!(!fetch_host_allowed("http://localhost/admin"));
        assert!(!fetch_host_allowed("http://LOCALHOST./a"));
        assert!(!fetch_host_allowed("http://127.0.0.1/"));
        assert!(!fetch_host_allowed("http://127.0.0.8/secret"));
        assert!(!fetch_host_allowed("http://[::1]/"));
        assert!(!fetch_host_allowed("http://[::ffff:127.0.0.1]/"));
        assert!(!fetch_host_allowed(
            "http://169.254.169.254/latest/meta-data"
        ));
        assert!(!fetch_host_allowed("http://10.0.0.1/x"));
        assert!(!fetch_host_allowed("http://192.168.1.20/"));
        assert!(!fetch_host_allowed("http://172.16.0.5/"));
        assert!(!fetch_host_allowed("http://2130706433/"));
        assert!(!fetch_host_allowed("http://0.0.0.0/"));
        assert!(!fetch_host_allowed("file:///etc/passwd"));
        assert!(!fetch_host_allowed("javascript:alert(1)"));
        assert!(fetch_host_allowed("https://example.com/a"));
        assert!(fetch_host_allowed("https://1.1.1.1/"));
        assert!(fetch_host_allowed("https://104.16.0.1/"));
        assert!(fetch_host_allowed("https://11.0.0.1/"));
        assert!(fetch_host_allowed("http://192.169.1.1/"));
        assert!(fetch_host_allowed("http://172.15.0.5/"));
        assert!(fetch_host_allowed("http://172.32.0.5/"));
    }

    #[test]
    fn matches_global_query_hits_keywords_and_dirty_urls_only() {
        let plugin = WebClipperPlugin::new();
        for query in [
            "clean url",
            "  Strip   Tracking ",
            "去追踪",
            "干净链接",
            "净化链接",
            "剪藏",
            "clip page",
            "markdown clip",
            "复制MD",
            "网页转markdown",
            "https://example.com/a?utm_source=nl",
            "https://example.com/watch?v=1&fbclid=abc",
        ] {
            assert!(plugin.matches_global_query(query), "{query}");
        }
        assert!(!plugin.matches_global_query("hello world"));
        assert!(!plugin.matches_global_query("https://example.com/search?q=rust"));
        assert!(!plugin.matches_global_query(""));
        assert!(!plugin.matches_global_query("   "));
        assert!(!plugin.matches_global_query("clipboard history"));
    }

    #[tokio::test]
    async fn query_with_active_browser_tab_offers_clean_link_and_clip() {
        let plugin = WebClipperPlugin::new();
        let cloned = plugin.clone();
        cloned.set_active_browser_tab(
            Some("Rust Blog".to_owned()),
            Some(
                "https://blog.rust-lang.org/2024/01/01/post?utm_source=twitter&fbclid=abc"
                    .to_owned(),
            ),
            Some("com.google.Chrome".to_owned()),
        );
        let cancel = CancellationToken::new();
        let items = plugin.query(&triggered(""), &cancel).await;
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "Copy Clean URL");
        assert_eq!(items[0].badge.as_deref(), Some("-2 trackers"));
        assert_eq!(
            items[0].subtitle,
            "https://blog.rust-lang.org/2024/01/01/post"
        );
        assert_eq!(
            copy_text(&items[0].primary_action),
            "https://blog.rust-lang.org/2024/01/01/post"
        );
        assert_eq!(items[1].title, "Copy Markdown Link");
        assert_eq!(items[1].badge.as_deref(), Some("MD Link"));
        assert_eq!(
            copy_text(&items[1].primary_action),
            "[Rust Blog](https://blog.rust-lang.org/2024/01/01/post)"
        );
        assert_eq!(items[2].title, "Clip Page as Markdown");
        match &items[2].primary_action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                assert_eq!(plugin_id, "web-clipper");
                assert_eq!(action_id, "clip_markdown");
                let parsed: ClipPayload = serde_json::from_str(payload).unwrap();
                assert_eq!(parsed.url, "https://blog.rust-lang.org/2024/01/01/post");
                assert_eq!(parsed.title, "Rust Blog");
                assert!(parsed.active_tab);
                assert_eq!(
                    parsed.browser_bundle_id.as_deref(),
                    Some("com.google.Chrome")
                );
            }
            other => panic!("expected clip action, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn explicit_url_wins_and_missing_target_prompts_for_clip() {
        let plugin = WebClipperPlugin::new();
        plugin.set_active_browser_tab(
            Some("Tab".to_owned()),
            Some("https://tab.example/home".to_owned()),
            Some("com.apple.Safari".to_owned()),
        );
        let cancel = CancellationToken::new();
        let items = plugin
            .query(&triggered("https://other.example/x?utm_source=a"), &cancel)
            .await;
        assert_eq!(items[0].badge.as_deref(), Some("-1 trackers"));
        assert_eq!(
            copy_text(&items[0].primary_action),
            "https://other.example/x"
        );
        assert_eq!(
            copy_text(&items[1].primary_action),
            "[other.example](https://other.example/x)"
        );
        match &items[2].primary_action {
            ItemAction::ExecutePlugin { payload, .. } => {
                let parsed: ClipPayload = serde_json::from_str(payload).unwrap();
                assert!(!parsed.active_tab);
                assert_eq!(parsed.url, "https://other.example/x");
                assert!(parsed.browser_bundle_id.is_none());
            }
            other => panic!("expected clip action, got {other:?}"),
        }

        plugin.set_active_browser_tab(None, None, None);
        let hint = plugin.query(&triggered(""), &cancel).await;
        assert_eq!(hint.len(), 1);
        assert!(matches!(
            hint[0].primary_action,
            ItemAction::CompleteQuery { ref query } if query == "clip "
        ));
        let dirty = plugin
            .query(&global("https://example.com/a?fbclid=1"), &cancel)
            .await;
        assert_eq!(dirty[0].title, "Copy Clean URL");
        assert_eq!(dirty[0].badge.as_deref(), Some("-1 trackers"));
        assert!(
            plugin
                .query(&global("hello world"), &cancel)
                .await
                .is_empty()
        );
        assert!(
            plugin
                .query(&global("https://example.com/search?q=rust"), &cancel)
                .await
                .is_empty()
        );
    }

    #[test]
    fn private_hosts_are_not_fetched_and_credentials_are_stripped() {
        assert!(fetch_url("http://127.0.0.1/a").is_none());
        assert!(fetch_url("http://localhost/a").is_none());
        assert!(fetch_url("http://169.254.169.254/latest").is_none());
        assert!(fetch_url("http://10.0.0.1/x").is_none());
        assert!(fetch_url("http://192.168.0.2/").is_none());
        assert!(fetch_url("http://100.64.0.1/").is_none());
        assert!(fetch_url("http://[fd00::1]/").is_none());
        assert!(fetch_url("http://[fe80::1]/").is_none());
        assert!(fetch_url("file:///tmp/a").is_none());
        let public = fetch_url("https://user:secret@example.com/a?q=1").unwrap();
        assert!(!public.contains("secret"));
        assert!(!public.contains("user"));
        assert!(public.starts_with("https://example.com/"));
    }

    #[test]
    fn rejects_ula_link_local_cgnat_and_loopback_redirects() {
        assert!(!fetch_host_allowed("http://[fd00::1]/"));
        assert!(!fetch_host_allowed("http://[fc00::1]/"));
        assert!(!fetch_host_allowed("http://[fe80::1]/"));
        assert!(!fetch_host_allowed("http://100.64.0.1/"));
        assert!(!fetch_host_allowed("http://100.127.255.255/"));
        assert!(fetch_host_allowed("http://100.128.0.1/"));
        assert!(!fetch_host_allowed("http://[::ffff:10.1.2.3]/"));
        assert!(!fetch_host_allowed("http://[::10.1.2.3]/"));
        let current = Url::parse("https://example.com/start").unwrap();
        let redirected = validate_redirect(&current, "http://127.0.0.1/").unwrap_err();
        assert!(matches!(redirected, FetchError::Private));
        let ula = validate_redirect(&current, "http://[fd00::1]/secret").unwrap_err();
        assert!(matches!(ula, FetchError::Private));
        let link_local = validate_redirect(&current, "http://[fe80::1]/").unwrap_err();
        assert!(matches!(link_local, FetchError::Private));
        let cgnat = validate_redirect(&current, "http://100.64.0.1/").unwrap_err();
        assert!(matches!(cgnat, FetchError::Private));
        assert!(validate_redirect(&current, "https://example.com/next").is_ok());
        assert!(matches!(
            validate_redirect(&current, "file:///etc/passwd").unwrap_err(),
            FetchError::Unavailable
        ));
    }

    #[test]
    fn applescript_is_whitelisted_and_does_not_embed_urls() {
        let chrome = browser_extract_script("com.google.Chrome").unwrap();
        assert!(chrome.contains("Google Chrome"));
        assert!(chrome.contains("execute javascript"));
        assert!(chrome.contains("document.querySelector('article')"));
        assert!(chrome.contains("document.querySelector('main')"));
        assert!(chrome.contains("document.body"));
        assert!(!chrome.contains("http://"));
        assert!(!chrome.contains("https://"));
        let safari = browser_extract_script("com.apple.Safari").unwrap();
        assert!(safari.contains("do JavaScript"));
        assert!(safari.contains("Safari"));
        assert!(
            browser_extract_script("company.thebrowser.Browser")
                .unwrap()
                .contains("Arc")
        );
        assert!(browser_extract_script("com.brave.Browser").is_some());
        assert!(browser_extract_script("com.microsoft.edgemac").is_some());
        assert!(browser_extract_script("com.vivaldi.Vivaldi").is_some());
        assert!(browser_extract_script("com.evil.Browser").is_none());
        assert!(browser_extract_script("com.google.Chrome; do shell script \"id\"").is_none());
    }

    #[tokio::test]
    async fn clip_private_host_copies_markdown_link_without_fetching() {
        let plugin = WebClipperPlugin::new();
        let cancel = CancellationToken::new();
        let payload = serde_json::to_string(&ClipPayload {
            url: "http://127.0.0.1/admin?utm_source=x".to_owned(),
            title: "Local".to_owned(),
            active_tab: false,
            browser_bundle_id: None,
        })
        .unwrap();
        let outcome = plugin
            .execute("clip_markdown", &payload, &cancel)
            .await
            .unwrap();
        assert!(outcome.close_launcher);
        assert_eq!(
            outcome.copy_text.as_deref(),
            Some("[Local](http://127.0.0.1/admin)")
        );
        let toast = outcome.toast.unwrap();
        assert!(
            toast.to_ascii_lowercase().contains("private")
                || toast.to_ascii_lowercase().contains("local")
        );
        let unknown = plugin.execute("nope", "", &cancel).await;
        assert!(unknown.is_err());
    }

    #[test]
    fn clipped_markdown_outcome_uses_the_cleaned_source() {
        let outcome = clipped_outcome(
            Some("Notes"),
            "https://example.com/post",
            "<h2>Inside</h2><p>Hello &amp; welcome</p><script>nope()</script>",
        );
        let markdown = outcome.copy_text.unwrap();
        assert!(markdown.starts_with("# Notes\n\n> Source: https://example.com/post\n\n"));
        assert!(markdown.contains("## Inside"));
        assert!(markdown.contains("Hello & welcome"));
        assert!(!markdown.contains("nope"));
        let toast = outcome.toast.unwrap();
        assert!(toast.starts_with("Clipped page as Markdown ("));
        assert!(toast.ends_with(" chars)"));
        assert!(outcome.close_launcher);
    }
}
