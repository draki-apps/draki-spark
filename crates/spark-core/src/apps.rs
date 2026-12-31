//! Installed applications and preference panes, with Alfred-style keyword latching.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use serde::{Deserialize, Serialize};

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};

const EXACT_NAME_BONUS: i64 = 4_000;
const EXACT_KEYWORD_BONUS: i64 = 800;
const LATCH_BONUS: i64 = 100_000;
const LATCH_MIN_LAUNCHES: u32 = 2;
const RECENCY_LIMIT: usize = 24;

/// One indexed application or settings pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
    pub bundle_id: Option<String>,
    pub is_setting: bool,
    pub keywords: Vec<String>,
}

#[derive(Debug, Default)]
struct QueryLaunch {
    count: u32,
    seq: u64,
}

/// In-memory application catalog plus launch memory for ranking.
#[derive(Debug, Default)]
pub struct AppIndex {
    entries: Vec<AppEntry>,
    launches: HashMap<(String, String), QueryLaunch>,
    frequency: HashMap<String, u32>,
    recency: VecDeque<String>,
    launch_seq: u64,
}

impl AppIndex {
    /// Scans macOS application folders, or XDG `.desktop` directories elsewhere.
    pub fn scan_system() -> Self {
        let entries = if cfg!(target_os = "macos") {
            collect_macos_apps()
        } else {
            collect_xdg_apps()
        };
        Self::from_entries(entries)
    }

    /// Builds an index, keeping the first entry for each path.
    pub fn from_entries(entries: Vec<AppEntry>) -> Self {
        let mut seen = HashSet::new();
        let mut unique = Vec::new();
        for entry in entries {
            if seen.insert(entry.path.clone()) {
                unique.push(entry);
            }
        }
        Self {
            entries: unique,
            ..Self::default()
        }
    }

    /// Indexed entries after path de-duplication.
    pub fn entries(&self) -> &[AppEntry] {
        &self.entries
    }

    /// Fuzzy-matches names and keywords, then applies latching and a bounded MRLU boost.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchItem> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Vec::new();
        }
        let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
        let mut matcher = new_matcher();
        let mut buffer = Vec::new();
        let latch = self.latch_winner(&normalize_query(query));
        let mut ranked = self.fuzzy_matches(query, &pattern, &mut matcher, &mut buffer);
        self.inject_latch(&latch, &mut ranked);
        let mut items = self.rank_matches(ranked, latch.as_deref());
        items.truncate(limit);
        items
    }

    /// Remembers a launch. Accepts either `(query, item_id)` or `(item_id, query)`.
    pub fn record_launch(&mut self, query: &str, item_id: &str) {
        let (query, item_id) = normalize_launch_args(query, item_id);
        if query.is_empty() || item_id.is_empty() {
            return;
        }
        let stat = self.launches.entry((query, item_id.clone())).or_default();
        stat.count = stat.count.saturating_add(1);
        self.launch_seq = self.launch_seq.saturating_add(1);
        stat.seq = self.launch_seq;
        let frequency = self.frequency.entry(item_id.clone()).or_insert(0);
        *frequency = frequency.saturating_add(1);
        self.recency.retain(|existing| existing != &item_id);
        self.recency.push_front(item_id);
        while self.recency.len() > RECENCY_LIMIT {
            self.recency.pop_back();
        }
    }

    fn fuzzy_matches<'a>(
        &'a self,
        query: &str,
        pattern: &Pattern,
        matcher: &mut Matcher,
        buffer: &mut Vec<char>,
    ) -> Vec<(&'a AppEntry, i64, String)> {
        self.entries
            .iter()
            .filter_map(|entry| {
                let base = match_base(entry, query, pattern, matcher, buffer)?;
                Some((entry, base, entry_id(entry)))
            })
            .collect()
    }

    fn inject_latch<'a>(
        &'a self,
        latch: &Option<String>,
        ranked: &mut Vec<(&'a AppEntry, i64, String)>,
    ) {
        let Some(latch_id) = latch else {
            return;
        };
        if ranked.iter().any(|(_, _, id)| id == latch_id) {
            return;
        }
        let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry_id(entry) == *latch_id)
        else {
            return;
        };
        ranked.push((entry, 0, latch_id.clone()));
    }

    fn rank_matches(
        &self,
        ranked: Vec<(&AppEntry, i64, String)>,
        latch: Option<&str>,
    ) -> Vec<SearchItem> {
        let mut items: Vec<SearchItem> = ranked
            .into_iter()
            .map(|(entry, base, id)| {
                let mut score = base + self.usage_boost(&id, base);
                if latch == Some(id.as_str()) {
                    score += LATCH_BONUS;
                }
                app_item(entry, score)
            })
            .collect();
        items.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.id.cmp(&right.id))
        });
        items
    }

    fn latch_winner(&self, query: &str) -> Option<String> {
        let mut best: Option<(u32, usize, u64, String)> = None;
        for ((recorded_query, item_id), stat) in &self.launches {
            if recorded_query != query || stat.count < LATCH_MIN_LAUNCHES {
                continue;
            }
            let recency = self
                .recency
                .iter()
                .position(|existing| existing == item_id)
                .unwrap_or(usize::MAX);
            if latch_is_better(stat, recency, best.as_ref()) {
                best = Some((stat.count, recency, stat.seq, item_id.clone()));
            }
        }
        best.map(|(_, _, _, id)| id)
    }

    fn usage_boost(&self, item_id: &str, base: i64) -> i64 {
        let freq = self.frequency.get(item_id).copied().unwrap_or(0).min(24);
        let raw = i64::from(freq) + self.recency_points(item_id);
        let cap = (base / 5).clamp(0, 48);
        raw.min(cap)
    }

    fn recency_points(&self, item_id: &str) -> i64 {
        let Some(index) = self.recency.iter().position(|existing| existing == item_id) else {
            return 0;
        };
        let index = i64::try_from(index).unwrap_or(i64::MAX);
        if index < 24 { 24 - index } else { 0 }
    }
}

fn latch_is_better(
    stat: &QueryLaunch,
    recency: usize,
    best: Option<&(u32, usize, u64, String)>,
) -> bool {
    let Some((count, rank, seq, _)) = best else {
        return true;
    };
    stat.count > *count
        || (stat.count == *count && recency < *rank)
        || (stat.count == *count && recency == *rank && stat.seq > *seq)
}

fn normalize_launch_args(query: &str, item_id: &str) -> (String, String) {
    let (query, item_id) = if looks_like_item_id(query) && !looks_like_item_id(item_id) {
        (item_id, query)
    } else {
        (query, item_id)
    };
    (normalize_query(query), item_id.trim().to_string())
}

fn looks_like_item_id(value: &str) -> bool {
    let value = value.trim();
    has_prefix_ignore_ascii(value, "app:") || has_prefix_ignore_ascii(value, "setting:")
}

fn has_prefix_ignore_ascii(value: &str, prefix: &str) -> bool {
    value.len() >= prefix.len() && value[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn normalize_query(query: &str) -> String {
    query.trim().to_lowercase()
}

fn new_matcher() -> Matcher {
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    Matcher::new(config)
}

fn match_base(
    entry: &AppEntry,
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<i64> {
    let fuzzy = best_fuzzy(entry, pattern, matcher, buffer);
    let name_exact = entry.name.eq_ignore_ascii_case(query);
    let keyword_exact = entry
        .keywords
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(query));
    let cjk_hit = cjk_entry_hit(entry, query);
    if fuzzy.is_none() && !name_exact && !keyword_exact && !cjk_hit {
        return None;
    }
    let mut base = i64::from(fuzzy.unwrap_or(0));
    if cjk_hit {
        base = base.max(60);
    }
    if name_exact {
        base += EXACT_NAME_BONUS;
    } else if keyword_exact || cjk_hit {
        base += EXACT_KEYWORD_BONUS;
    }
    Some(base)
}

fn contains_cjk(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch))
}

fn cjk_text_hit(field: &str, query: &str) -> bool {
    if !contains_cjk(query) {
        return false;
    }
    let query = query.trim().to_ascii_lowercase();
    let field = field.trim().to_ascii_lowercase();
    if query.chars().count() < 2 || field.chars().count() < 2 {
        return false;
    }
    field.contains(&query) || query.contains(&field)
}

fn cjk_entry_hit(entry: &AppEntry, query: &str) -> bool {
    cjk_text_hit(&entry.name, query)
        || entry
            .keywords
            .iter()
            .any(|keyword| cjk_text_hit(keyword, query))
}

fn best_fuzzy(
    entry: &AppEntry,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<u32> {
    let mut best = None;
    score_field(&entry.name, pattern, matcher, buffer, &mut best);
    for keyword in &entry.keywords {
        score_field(keyword, pattern, matcher, buffer, &mut best);
    }
    best
}

fn score_field(
    field: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
    best: &mut Option<u32>,
) {
    if field.is_empty() {
        return;
    }
    let Some(score) = pattern.score(Utf32Str::new(field, buffer), matcher) else {
        return;
    };
    *best = Some(best.map_or(score, |current| current.max(score)));
}

fn entry_id(entry: &AppEntry) -> String {
    let prefix = if entry.is_setting { "setting" } else { "app" };
    format!("{prefix}:{}", entry.path)
}

fn app_item(entry: &AppEntry, score: i64) -> SearchItem {
    SearchItem {
        id: entry_id(entry),
        title: entry.name.clone(),
        subtitle: if entry.is_setting {
            entry
                .bundle_id
                .clone()
                .unwrap_or_else(|| entry.path.clone())
        } else {
            entry.path.clone()
        },
        kind: if entry.is_setting {
            ItemKind::SystemSetting
        } else {
            ItemKind::Application
        },
        icon_key: if entry.is_setting { "setting" } else { "app" }.to_string(),
        path: Some(entry.path.clone()),
        preview_text: None,
        badge: None,
        autocomplete: Some(entry.name.clone()),
        score,
        primary_action: ItemAction::OpenPath {
            path: entry.path.clone(),
        },
        secondary_actions: path_actions(&entry.path),
    }
}

fn path_actions(path: &str) -> Vec<NamedAction> {
    vec![
        NamedAction {
            id: "reveal-in-finder".to_string(),
            label: "Reveal in Finder".to_string(),
            shortcut_hint: "Cmd+R".to_string(),
            action: ItemAction::RevealInFinder {
                path: path.to_string(),
            },
        },
        NamedAction {
            id: "copy-path".to_string(),
            label: "Copy Path".to_string(),
            shortcut_hint: "Cmd+Shift+C".to_string(),
            action: ItemAction::CopyPath {
                path: path.to_string(),
            },
        },
    ]
}

fn collect_macos_apps() -> Vec<AppEntry> {
    let mut entries = Vec::new();
    for root in macos_app_roots(dirs::home_dir()) {
        scan_bundle_tree(&root, 1, &mut entries);
    }
    if let Some(entry) = load_bundle(Path::new("/System/Library/CoreServices/Finder.app")) {
        entries.push(entry);
    }
    scan_bundle_tree(
        Path::new("/System/Library/PreferencePanes"),
        1,
        &mut entries,
    );
    entries
}

fn macos_app_roots(home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
    ];
    if let Some(home) = home {
        roots.push(home.join("Applications"));
    }
    roots
}

fn scan_bundle_tree(root: &Path, remaining_depth: u8, entries: &mut Vec<AppEntry>) {
    let Ok(read) = std::fs::read_dir(root) else {
        return;
    };
    for item in read.flatten() {
        visit_bundle_child(item.path(), remaining_depth, entries);
    }
}

fn visit_bundle_child(path: PathBuf, remaining_depth: u8, entries: &mut Vec<AppEntry>) {
    let Some(name) = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        return;
    };
    if name.starts_with('.') {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return;
    };
    if is_bundle_name(&name) {
        if let Some(entry) = load_bundle(&path) {
            entries.push(entry);
        }
        return;
    }
    if meta.file_type().is_symlink() || !meta.is_dir() || remaining_depth == 0 {
        return;
    }
    scan_bundle_tree(&path, remaining_depth - 1, entries);
}

fn is_bundle_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".app") || lower.ends_with(".prefpane")
}

fn is_pref_pane(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("prefPane"))
}

/// Display name from `CFBundleDisplayName`, then `CFBundleName`, then the bundle stem.
pub fn bundle_display_name(path: &Path) -> Option<String> {
    load_bundle(path).map(|entry| entry.name)
}

/// Icon file or asset-catalog names declared by the bundle's `Info.plist`.
pub fn bundle_icon_candidates(path: &Path) -> Vec<String> {
    let xml = read_info_plist(path);
    let mut names = Vec::new();
    for key in ["CFBundleIconFile", "CFBundleIconName"] {
        let Some(value) = plist_value(xml.as_deref(), key) else {
            continue;
        };
        if names
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&value))
        {
            continue;
        }
        names.push(value);
    }
    names
}

fn load_bundle(path: &Path) -> Option<AppEntry> {
    if !path.exists() {
        return None;
    }
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let xml = read_info_plist(path);
    let name = plist_value(xml.as_deref(), "CFBundleDisplayName")
        .or_else(|| plist_value(xml.as_deref(), "CFBundleName"))
        .unwrap_or(stem);
    let bundle_id = plist_value(xml.as_deref(), "CFBundleIdentifier");
    let mut keywords = bundle_keywords(bundle_id.as_deref());
    extend_keywords(&mut keywords, &name, localized_bundle_names(path));
    Some(AppEntry {
        name,
        path: path.to_string_lossy().into_owned(),
        bundle_id,
        is_setting: is_pref_pane(path),
        keywords,
    })
}

fn read_info_plist(bundle: &Path) -> Option<String> {
    let plist_path = bundle.join("Contents").join("Info.plist");
    let bytes = std::fs::read(&plist_path).ok()?;
    if bytes.starts_with(b"bplist") {
        return convert_binary_plist(&plist_path);
    }
    String::from_utf8(bytes).ok()
}

fn convert_binary_plist(path: &Path) -> Option<String> {
    let output = std::process::Command::new("plutil")
        .args(["-convert", "xml1", "-o", "-"])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

fn plist_value(xml: Option<&str>, key: &str) -> Option<String> {
    let xml = xml?;
    let needle = format!("<key>{key}</key>");
    let start = xml.find(&needle)?;
    let after = &xml[start + needle.len()..];
    let next_key = after.find("<key>").unwrap_or(after.len());
    let window = &after[..next_key];
    let open = window.find("<string>")?;
    let rest = &window[open + "<string>".len()..];
    let end = rest.find("</string>")?;
    let value = unescape_xml(rest[..end].trim());
    if value.is_empty() { None } else { Some(value) }
}

fn unescape_xml(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

const ZH_LOCALES: &[&str] = &[
    "zh_CN", "zh-Hans", "zh_Hans", "zh-CN", "zh", "zh_TW", "zh_HK", "zh-Hant",
];

const ZH_LPROJ: &[&str] = &[
    "zh_CN.lproj",
    "zh-Hans.lproj",
    "zh_Hans.lproj",
    "zh-CN.lproj",
    "zh.lproj",
    "zh_TW.lproj",
    "zh_HK.lproj",
    "zh-Hant.lproj",
];

const ZH_DESKTOP_KEYS: &[&str] = &[
    "Name[zh_CN]",
    "Name[zh-CN]",
    "Name[zh_Hans]",
    "Name[zh-Hans]",
    "Name[zh]",
    "Name[zh_TW]",
    "Name[zh_HK]",
    "GenericName[zh_CN]",
    "GenericName[zh-Hans]",
];

fn localized_bundle_names(bundle: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let resources = bundle.join("Contents").join("Resources");
    if let Some(text) = read_resource_text(&resources.join("InfoPlist.loctable")) {
        for locale in ZH_LOCALES {
            if let Some(dict) = plist_dict_after_key(&text, locale) {
                push_plist_names(&mut names, dict);
            }
        }
    }
    for locale in ZH_LPROJ {
        if let Some(text) = read_resource_text(&resources.join(locale).join("InfoPlist.strings")) {
            push_strings_names(&mut names, &text);
        }
    }
    names
}

fn localized_desktop_names(fields: &HashMap<String, String>) -> Vec<String> {
    let mut names = Vec::new();
    for key in ZH_DESKTOP_KEYS {
        if let Some(value) = fields.get(*key) {
            push_name(&mut names, value.clone());
        }
    }
    names
}

fn extend_keywords(
    keywords: &mut Vec<String>,
    primary: &str,
    aliases: impl IntoIterator<Item = String>,
) {
    for alias in aliases {
        let alias = alias.trim();
        if alias.is_empty() || alias.eq_ignore_ascii_case(primary) {
            continue;
        }
        if keywords
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(alias))
        {
            continue;
        }
        keywords.push(alias.to_string());
    }
}

fn push_name(names: &mut Vec<String>, value: String) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    if names
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(value))
    {
        return;
    }
    names.push(value.to_string());
}

fn push_plist_names(names: &mut Vec<String>, xml: &str) {
    for key in ["CFBundleDisplayName", "CFBundleName"] {
        if let Some(value) = plist_value(Some(xml), key) {
            push_name(names, value);
        }
    }
}

fn push_strings_names(names: &mut Vec<String>, text: &str) {
    if text.contains("<key>") {
        push_plist_names(names, text);
        return;
    }
    let cleaned = strip_strings_comments(text);
    for key in ["CFBundleDisplayName", "CFBundleName"] {
        if let Some(value) = strings_assignment(&cleaned, key) {
            push_name(names, value);
        }
    }
}

fn plist_dict_after_key<'a>(xml: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("<key>{key}</key>");
    let mut rest = xml;
    while let Some(pos) = rest.find(&needle) {
        let after = &rest[pos + needle.len()..];
        let trimmed = after.trim_start();
        if let Some(body) = trimmed.strip_prefix("<dict>") {
            return matching_dict_body(body);
        }
        rest = &rest[pos + needle.len()..];
    }
    None
}

fn matching_dict_body(body: &str) -> Option<&str> {
    let bytes = body.as_bytes();
    let mut depth = 1;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"<dict>") {
            depth += 1;
            index += "<dict>".len();
            continue;
        }
        if bytes[index..].starts_with(b"</dict>") {
            depth -= 1;
            if depth == 0 {
                return Some(&body[..index]);
            }
            index += "</dict>".len();
            continue;
        }
        index += 1;
    }
    None
}

fn strip_strings_comments(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '/' && chars.peek() == Some(&'/') {
            chars.next();
            for next in chars.by_ref() {
                if next == '\n' {
                    out.push('\n');
                    break;
                }
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(next) = chars.next() {
                if next == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn strings_assignment(text: &str, key: &str) -> Option<String> {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        if unquote_strings(lhs.trim()) != key {
            continue;
        }
        let value = unquote_strings(rhs.trim().trim_end_matches(';').trim());
        if value.is_empty() {
            return None;
        }
        return Some(value);
    }
    None
}

fn unquote_strings(value: &str) -> String {
    let value = value.trim();
    let quoted = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'));
    let Some(inner) = quoted else {
        return value.trim_matches('\'').to_string();
    };
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn read_resource_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(b"bplist") {
        return convert_binary_plist(path);
    }
    decode_resource_bytes(&bytes)
}

fn decode_resource_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(bytes[3..].to_vec()).ok();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&bytes[2..], true);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&bytes[2..], false);
    }
    if let Ok(text) = String::from_utf8(bytes.to_vec()) {
        return Some(text);
    }
    if bytes.len().is_multiple_of(2) {
        if let Some(text) = decode_utf16(bytes, true) {
            return Some(text);
        }
        if let Some(text) = decode_utf16(bytes, false) {
            return Some(text);
        }
    }
    None
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Option<String> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| {
            if little_endian {
                u16::from_le_bytes(*chunk)
            } else {
                u16::from_be_bytes(*chunk)
            }
        })
        .collect();
    String::from_utf16(&units).ok()
}

fn bundle_keywords(bundle_id: Option<&str>) -> Vec<String> {
    let Some(bundle_id) = bundle_id else {
        return Vec::new();
    };
    let mut keywords = vec![bundle_id.to_string()];
    if let Some(last) = bundle_id.rsplit('.').next()
        && last != bundle_id
        && !last.is_empty()
    {
        keywords.push(last.to_string());
    }
    keywords
}

fn collect_xdg_apps() -> Vec<AppEntry> {
    let mut entries = Vec::new();
    for dir in xdg_application_dirs() {
        scan_desktop_dir(&dir, &mut entries);
    }
    entries
}

fn xdg_application_dirs() -> Vec<PathBuf> {
    application_dirs(
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("XDG_DATA_DIRS"),
        dirs::home_dir(),
    )
}

fn application_dirs(
    data_home: Option<OsString>,
    data_dirs: Option<OsString>,
    home: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(data_home) = data_home {
        dirs.push(PathBuf::from(data_home).join("applications"));
    } else if let Some(home) = home {
        dirs.push(home.join(".local/share/applications"));
    }
    if let Some(data_dirs) = data_dirs {
        for dir in std::env::split_paths(&data_dirs) {
            dirs.push(dir.join("applications"));
        }
    } else {
        dirs.push(PathBuf::from("/usr/share/applications"));
        dirs.push(PathBuf::from("/usr/local/share/applications"));
    }
    dirs
}

fn scan_desktop_dir(dir: &Path, entries: &mut Vec<AppEntry>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for item in read.flatten() {
        let path = item.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_dir() || path.is_dir() {
            continue;
        }
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        if name.starts_with('.') || !name.ends_with(".desktop") {
            continue;
        }
        if let Some(entry) = load_desktop_file(&path) {
            entries.push(entry);
        }
    }
}

fn load_desktop_file(path: &Path) -> Option<AppEntry> {
    let text = std::fs::read_to_string(path).ok()?;
    let fields = desktop_fields(&text);
    if flag_true(fields.get("NoDisplay")) || flag_true(fields.get("Hidden")) {
        return None;
    }
    if let Some(kind) = fields.get("Type")
        && !kind.eq_ignore_ascii_case("Application")
    {
        return None;
    }
    let name = fields.get("Name")?.trim();
    if name.is_empty() {
        return None;
    }
    let mut keywords = desktop_keywords(fields.get("Keywords"));
    extend_keywords(&mut keywords, name, localized_desktop_names(&fields));
    Some(AppEntry {
        name: name.to_string(),
        path: path.to_string_lossy().into_owned(),
        bundle_id: None,
        is_setting: has_settings_category(fields.get("Categories")),
        keywords,
    })
}

fn desktop_fields(text: &str) -> HashMap<String, String> {
    let mut in_entry = true;
    let mut fields = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            in_entry = &line[1..line.len() - 1] == "Desktop Entry";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || fields.contains_key(key) {
            continue;
        }
        fields.insert(key.to_string(), value.trim().to_string());
    }
    fields
}

fn flag_true(value: Option<&String>) -> bool {
    value.is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

fn has_settings_category(value: Option<&String>) -> bool {
    value.is_some_and(|raw| {
        raw.split(';')
            .any(|token| token.trim().eq_ignore_ascii_case("Settings"))
    })
}

fn desktop_keywords(value: Option<&String>) -> Vec<String> {
    value
        .map(|raw| {
            raw.split(';')
                .map(str::trim)
                .filter(|token| !token.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, path: &str, setting: bool, keywords: &[&str]) -> AppEntry {
        AppEntry {
            name: name.to_string(),
            path: path.to_string(),
            bundle_id: None,
            is_setting: setting,
            keywords: keywords
                .iter()
                .map(|keyword| (*keyword).to_string())
                .collect(),
        }
    }

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn index_is_send_sync_and_dedupes_paths() {
        assert_send_sync::<AppIndex>();
        let index = AppIndex::from_entries(vec![
            entry("First", "/same", false, &[]),
            entry("Second", "/same", false, &["second"]),
            entry("Other", "/other", false, &[]),
        ]);
        assert_eq!(index.entries().len(), 2);
        assert_eq!(index.entries()[0].name, "First");
        assert!(index.search("", 5).is_empty());
        assert!(index.search("first", 0).is_empty());
    }

    #[test]
    fn ranking_latches_after_two_launches_and_keeps_exact_names() {
        let mut index = AppIndex::from_entries(vec![
            entry("Notes", "/Apps/Notes.app", false, &["memo"]),
            entry("Notion", "/Apps/Notion.app", false, &[]),
            entry("Safari", "/Apps/Safari.app", false, &[]),
            entry(
                "Safari Technology Preview",
                "/Apps/SafariTech.app",
                false,
                &[],
            ),
        ]);
        let notes_id = "app:/Apps/Notes.app";
        let notion_id = "app:/Apps/Notion.app";
        index.record_launch("notes", notion_id);
        assert_eq!(index.search("notes", 5)[0].title, "Notes");
        index.record_launch("notes", notion_id);
        assert_eq!(index.search("notes", 5)[0].title, "Notion");

        index.record_launch("nomatch", notes_id);
        index.record_launch(notes_id, "nomatch");
        assert_eq!(index.search("nomatch", 5)[0].title, "Notes");

        let mut tie = AppIndex::from_entries(vec![
            entry("Alpha", "/Apps/Alpha.app", false, &[]),
            entry("Beta", "/Apps/Beta.app", false, &[]),
        ]);
        tie.record_launch("q", "app:/Apps/Alpha.app");
        tie.record_launch("q", "app:/Apps/Alpha.app");
        tie.record_launch("q", "app:/Apps/Beta.app");
        tie.record_launch("q", "app:/Apps/Beta.app");
        assert_eq!(tie.search("q", 5)[0].title, "Beta");
        tie.record_launch("q", "app:/Apps/Alpha.app");
        assert_eq!(tie.search("q", 5)[0].title, "Alpha");

        for _ in 0..8 {
            index.record_launch("preview", "app:/Apps/SafariTech.app");
        }
        let safari = index.search("safari", 5);
        assert_eq!(safari[0].title, "Safari");
        assert!(
            safari
                .iter()
                .any(|item| item.title == "Safari Technology Preview")
        );
        let upper = index.search("SAFARI", 5);
        assert_eq!(upper[0].title, "Safari");

        let memo = index.search("memo", 5);
        assert_eq!(memo[0].title, "Notes");
        assert!(memo[0].score < index.search("Notes", 5)[0].score);
    }

    #[test]
    fn application_subtitle_is_path_not_bundle_identifier() {
        let index = AppIndex::from_entries(vec![AppEntry {
            name: "fastnet".to_string(),
            path: "/Applications/fastnet.app".to_string(),
            bundle_id: Some("com.fastnet.fast".to_string()),
            is_setting: false,
            keywords: vec!["com.fastnet.fast".to_string()],
        }]);
        let item = &index.search("fastnet", 1)[0];
        assert_eq!(item.title, "fastnet");
        assert_eq!(item.subtitle, "/Applications/fastnet.app");
        assert_eq!(item.icon_key, "app");
        assert!(item.badge.is_none());

        let root = tempfile::tempdir().unwrap();
        let bundle = root.path().join("Demo.app");
        std::fs::create_dir_all(bundle.join("Contents")).unwrap();
        std::fs::write(
            bundle.join("Contents").join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key><string>Demo App</string>
<key>CFBundleName</key><string>demo</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundleIconName</key><string>AppIcon</string>
</dict></plist>"#,
        )
        .unwrap();
        assert_eq!(bundle_display_name(&bundle).as_deref(), Some("Demo App"));
        assert_eq!(bundle_icon_candidates(&bundle), vec!["AppIcon".to_string()]);
    }

    #[test]
    fn settings_expose_path_actions() {
        let index = AppIndex::from_entries(vec![entry(
            "Sound",
            "/System/Library/PreferencePanes/Sound.prefPane",
            true,
            &[],
        )]);
        let item = &index.search("sound", 5)[0];
        assert_eq!(item.kind, ItemKind::SystemSetting);
        assert_eq!(item.icon_key, "setting");
        assert_eq!(
            item.id,
            "setting:/System/Library/PreferencePanes/Sound.prefPane"
        );
        assert_eq!(
            item.path.as_deref(),
            Some("/System/Library/PreferencePanes/Sound.prefPane")
        );
        assert!(matches!(item.primary_action, ItemAction::OpenPath { .. }));
        assert_eq!(item.secondary_actions[0].shortcut_hint, "Cmd+R");
        assert!(matches!(
            item.secondary_actions[0].action,
            ItemAction::RevealInFinder { .. }
        ));
        assert_eq!(item.secondary_actions[1].shortcut_hint, "Cmd+Shift+C");
        assert!(matches!(
            item.secondary_actions[1].action,
            ItemAction::CopyPath { .. }
        ));
    }

    #[test]
    fn scans_xml_bundles_without_following_symlink_directories() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("Amp.app");
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        std::fs::write(
            app.join("Contents").join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key>
<string>Foo &amp; Bar</string>
<key>CFBundleName</key>
<string>Ignored</string>
<key>CFBundleIdentifier</key>
<string>com.example.foo</string>
</dict></plist>"#,
        )
        .unwrap();
        std::fs::create_dir_all(root.path().join("Nested").join("Beta.app")).unwrap();
        std::fs::create_dir_all(root.path().join("Nested").join("Deep").join("Gamma.app")).unwrap();
        std::fs::create_dir_all(root.path().join(".Hidden.app")).unwrap();
        std::fs::create_dir_all(app.join("Contents").join("Inner.app")).unwrap();
        let pane = root.path().join("Sound.prefPane");
        std::fs::create_dir_all(pane.join("Contents")).unwrap();
        std::fs::write(
            pane.join("Contents").join("Info.plist"),
            "<plist><dict><key>CFBundleName</key><string>Sound</string></dict></plist>",
        )
        .unwrap();

        let mut entries = Vec::new();
        scan_bundle_tree(root.path(), 1, &mut entries);
        let amp = entries
            .iter()
            .find(|entry| entry.path.ends_with("Amp.app"))
            .unwrap();
        assert_eq!(amp.name, "Foo & Bar");
        assert_eq!(
            amp.keywords,
            vec!["com.example.foo".to_string(), "foo".to_string()]
        );
        assert!(!amp.is_setting);
        assert!(entries.iter().any(|entry| entry.path.ends_with("Beta.app")));
        assert!(
            entries
                .iter()
                .all(|entry| !entry.path.contains("Gamma.app"))
        );
        assert!(
            entries
                .iter()
                .all(|entry| !entry.path.contains("Inner.app"))
        );
        assert!(
            entries
                .iter()
                .all(|entry| !entry.path.contains(".Hidden.app"))
        );
        let sound = entries
            .iter()
            .find(|entry| entry.path.ends_with("Sound.prefPane"))
            .unwrap();
        assert!(sound.is_setting);
        assert_eq!(sound.name, "Sound");

        #[cfg(unix)]
        {
            let outside = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(outside.path().join("Outside.app")).unwrap();
            std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).unwrap();
            let mut linked = Vec::new();
            scan_bundle_tree(root.path(), 1, &mut linked);
            assert!(
                linked
                    .iter()
                    .all(|entry| !entry.path.contains("Outside.app"))
            );
        }
    }

    #[test]
    fn parses_desktop_entries_without_leaving_the_directory() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("files.desktop"),
            "Name=Files & Stuff\nType=Application\nCategories=Utility;Settings;\nKeywords=fm;files;\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join("hidden.desktop"),
            "[Desktop Entry]\nName=Hidden\nType=Application\nNoDisplay=true\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join("link.desktop"),
            "[Desktop Entry]\nName=Link\nType=Link\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join("headerless.desktop"),
            "Name=Headerless\n\n[Desktop Action New]\nName=Other\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join("other.desktop"),
            "[Desktop Action]\nName=Nope\nType=Application\n",
        )
        .unwrap();
        std::fs::create_dir(root.path().join("nested")).unwrap();
        std::fs::write(
            root.path().join("nested").join("deep.desktop"),
            "[Desktop Entry]\nName=Deep\nType=Application\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            let elsewhere = tempfile::tempdir().unwrap();
            std::fs::write(
                elsewhere.path().join("ghost.desktop"),
                "[Desktop Entry]\nName=Ghost\nType=Application\n",
            )
            .unwrap();
            std::os::unix::fs::symlink(elsewhere.path(), root.path().join("alias")).unwrap();
        }

        let mut entries = Vec::new();
        scan_desktop_dir(root.path(), &mut entries);
        let names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert!(names.contains(&"Files & Stuff"));
        assert!(names.contains(&"Headerless"));
        assert!(!names.contains(&"Hidden"));
        assert!(!names.contains(&"Link"));
        assert!(!names.contains(&"Nope"));
        assert!(!names.contains(&"Deep"));
        assert!(!names.contains(&"Ghost"));
        let files = entries
            .iter()
            .find(|entry| entry.name == "Files & Stuff")
            .unwrap();
        assert!(files.is_setting);
        assert_eq!(files.keywords, vec!["fm".to_string(), "files".to_string()]);
    }

    #[test]
    fn xdg_dirs_follow_the_spec_and_macos_roots_include_home() {
        let dirs = application_dirs(
            Some(OsString::from("/tmp/data")),
            Some(OsString::from("/a:/b")),
            Some(PathBuf::from("/home/me")),
        );
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/tmp/data/applications"),
                PathBuf::from("/a/applications"),
                PathBuf::from("/b/applications"),
            ]
        );
        let defaults = application_dirs(None, None, Some(PathBuf::from("/home/me")));
        assert_eq!(
            defaults,
            vec![
                PathBuf::from("/home/me/.local/share/applications"),
                PathBuf::from("/usr/share/applications"),
                PathBuf::from("/usr/local/share/applications"),
            ]
        );
        let roots = macos_app_roots(Some(PathBuf::from("/Users/me")));
        assert!(roots.iter().any(|path| path.ends_with("Applications")));
        assert!(roots.iter().any(|path| path.ends_with("Utilities")));
    }

    #[test]
    fn scan_system_indexes_finder_on_macos() {
        let index = AppIndex::scan_system();
        #[cfg(target_os = "macos")]
        {
            assert!(
                index
                    .entries()
                    .iter()
                    .any(|entry| { entry.path.ends_with("Finder.app") || entry.name == "Finder" }),
                "expected Finder in the system scan"
            );
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = index.entries();
        }
    }

    #[test]
    fn chinese_localized_names_stay_aliases_and_match() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("Calculator.app");
        std::fs::create_dir_all(app.join("Contents/Resources/zh_CN.lproj")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key><string>Calculator</string>
<key>CFBundleName</key><string>Calculator</string>
<key>CFBundleIdentifier</key><string>com.apple.calculator</string>
</dict></plist>"#,
        )
        .unwrap();
        let mut utf16: Vec<u8> = vec![0xFF, 0xFE];
        let body = r#"/* ignore */
"CFBundleDisplayName" = "计算器";
// "CFBundleName" = "错误";
"#;
        for unit in body.encode_utf16() {
            utf16.extend(unit.to_le_bytes());
        }
        std::fs::write(
            app.join("Contents/Resources/zh_CN.lproj/InfoPlist.strings"),
            utf16,
        )
        .unwrap();

        let pane = root.path().join("Sound.prefPane");
        std::fs::create_dir_all(pane.join("Contents/Resources")).unwrap();
        std::fs::write(
            pane.join("Contents/Info.plist"),
            "<plist><dict><key>CFBundleName</key><string>Sound</string></dict></plist>",
        )
        .unwrap();
        std::fs::write(
            pane.join("Contents/Resources/InfoPlist.loctable"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>LocProvenance</key>
<dict><key>zh_CN</key><integer>1</integer></dict>
<key>zh_CN</key>
<dict>
<key>CFBundleDisplayName</key><string>声音</string>
<key>CFBundleName</key><string>声音</string>
</dict>
</dict></plist>"#,
        )
        .unwrap();

        let calculator = load_bundle(&app).unwrap();
        assert_eq!(calculator.name, "Calculator");
        assert!(
            calculator
                .keywords
                .iter()
                .any(|keyword| keyword == "计算器")
        );
        assert!(
            calculator
                .keywords
                .iter()
                .any(|keyword| keyword == "com.apple.calculator")
        );
        let sound = load_bundle(&pane).unwrap();
        assert_eq!(sound.name, "Sound");
        assert!(sound.is_setting);
        assert!(sound.keywords.iter().any(|keyword| keyword == "声音"));

        let index = AppIndex::from_entries(vec![calculator, sound]);
        assert_eq!(index.search("计算器", 5)[0].title, "Calculator");
        assert_eq!(index.search("计算", 5)[0].title, "Calculator");
        assert_eq!(index.search("声音", 5)[0].title, "Sound");
        assert_eq!(index.search("Calculator", 5)[0].title, "Calculator");
        assert!(index.search("访达", 5).is_empty());

        let desktop = root.path().join("apps");
        std::fs::create_dir_all(&desktop).unwrap();
        std::fs::write(
            desktop.join("files.desktop"),
            "[Desktop Entry]\nName=Files\nName[zh_CN]=文件\nType=Application\nKeywords=fm;\n",
        )
        .unwrap();
        let mut entries = Vec::new();
        scan_desktop_dir(&desktop, &mut entries);
        assert_eq!(entries[0].name, "Files");
        assert_eq!(
            entries[0].keywords,
            vec!["fm".to_string(), "文件".to_string()]
        );
        let files = AppIndex::from_entries(entries);
        assert_eq!(files.search("文件", 3)[0].title, "Files");
    }
}
