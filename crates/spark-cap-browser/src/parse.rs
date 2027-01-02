//! Parsers for the AppleScript record format. They never spawn a process.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use crate::catalog::{ActiveBrowserTab, BrowserTab};

pub(crate) const FIELD_SEP: char = '\u{1f}';
pub(crate) const RECORD_SEP: char = '\u{1e}';
pub(crate) const MAX_TAB_URL_BYTES: usize = 16 * 1024;
pub(crate) const MAX_TAB_TITLE_CHARS: usize = 512;

pub(crate) fn parse_tab_list(
    output: &str,
    browser_id: &str,
    browser_name: &str,
    bundle_id: &str,
) -> Vec<BrowserTab> {
    let mut tabs = Vec::new();
    for record in output.split(RECORD_SEP) {
        if record.trim().is_empty() {
            continue;
        }
        let mut parts = record.splitn(5, FIELD_SEP);
        let Some(window_raw) = parts.next() else {
            continue;
        };
        let Some(tab_raw) = parts.next() else {
            continue;
        };
        let Some(active_raw) = parts.next() else {
            continue;
        };
        let Some(url_raw) = parts.next() else {
            continue;
        };
        let Some(title_raw) = parts.next() else {
            continue;
        };
        let Ok(window_index) = window_raw.trim().parse::<u32>() else {
            continue;
        };
        let Ok(tab_index) = tab_raw.trim().parse::<u32>() else {
            continue;
        };
        if window_index == 0 || tab_index == 0 {
            continue;
        }
        let Some(url) = sanitize_listed_url(url_raw) else {
            continue;
        };
        tabs.push(BrowserTab {
            browser_id: browser_id.to_owned(),
            browser_name: browser_name.to_owned(),
            bundle_id: bundle_id.to_owned(),
            window_index,
            tab_index,
            title: sanitize_tab_title(title_raw),
            url: url.to_owned(),
            is_active: is_active_marker(active_raw),
        });
    }
    tabs
}

pub(crate) fn parse_active_tab(
    output: &str,
    browser_id: &str,
    browser_name: &str,
    bundle_id: &str,
) -> Option<ActiveBrowserTab> {
    let output = output.trim_matches(['\r', '\n', '\0']);
    if output.trim().is_empty() {
        return None;
    }
    if output.contains(RECORD_SEP) || output.matches(FIELD_SEP).count() >= 4 {
        let tabs = parse_tab_list(output, browser_id, browser_name, bundle_id);
        let tab = tabs
            .iter()
            .find(|tab| tab.is_active)
            .or_else(|| (tabs.len() == 1).then(|| &tabs[0]))?;
        return active_from_parts(browser_id, browser_name, bundle_id, &tab.title, &tab.url);
    }
    let (title, url) = output.split_once(FIELD_SEP)?;
    active_from_parts(browser_id, browser_name, bundle_id, title, url)
}

fn active_from_parts(
    browser_id: &str,
    browser_name: &str,
    bundle_id: &str,
    title: &str,
    url: &str,
) -> Option<ActiveBrowserTab> {
    let url = sanitize_page_url(url)?;
    Some(ActiveBrowserTab {
        browser_id: browser_id.to_owned(),
        browser_name: browser_name.to_owned(),
        bundle_id: bundle_id.to_owned(),
        title: sanitize_tab_title(title),
        url: url.to_owned(),
    })
}

pub(crate) fn sanitize_listed_url(raw: &str) -> Option<&str> {
    let url = raw.trim();
    if url.is_empty()
        || url.len() > MAX_TAB_URL_BYTES
        || url.bytes().any(|b| b < 0x20 || b == 0x7f)
        || url.eq_ignore_ascii_case("missing value")
        || starts_with_ascii_ci(url, "javascript:")
        || starts_with_ascii_ci(url, "vbscript:")
    {
        return None;
    }
    Some(url)
}

pub(crate) fn sanitize_page_url(raw: &str) -> Option<&str> {
    let url = sanitize_listed_url(raw)?;
    (!starts_with_ascii_ci(url, "about:blank")).then_some(url)
}

pub(crate) fn sanitize_tab_title(raw: &str) -> String {
    let trimmed = raw.trim_matches(['\r', '\n', '\0']);
    let mut out = String::with_capacity(trimmed.len().min(MAX_TAB_TITLE_CHARS * 4));
    let mut chars = 0usize;
    for ch in trimmed.chars() {
        if chars >= MAX_TAB_TITLE_CHARS {
            break;
        }
        if ch == '\t' || ch == '\n' || !ch.is_control() {
            out.push(ch);
            chars += 1;
        }
    }
    out
}

fn starts_with_ascii_ci(value: &str, prefix: &str) -> bool {
    value
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn is_active_marker(raw: &str) -> bool {
    matches!(raw.trim(), "1" | "true" | "yes" | "*" | "current")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(window: u32, tab: u32, active: bool, url: &str, title: &str) -> String {
        format!(
            "{window}{FIELD_SEP}{tab}{FIELD_SEP}{marker}{FIELD_SEP}{url}{FIELD_SEP}{title}{RECORD_SEP}",
            marker = if active { "1" } else { "0" },
        )
    }

    #[test]
    fn parses_chromium_windows_active_marker_and_rich_titles() {
        let title = "Pipeline | 标签\t页\n第二行";
        let output = format!(
            "{}{}{}",
            record(1, 1, false, "https://example.com/a", title),
            record(1, 2, true, "https://docs.rs/tokio", "Tokio 中文"),
            record(2, 1, false, "https://news.ycombinator.com", "Second window"),
        );
        let skipped = format!("{output}{}", record(2, 2, false, "   ", "empty"));
        let tabs = parse_tab_list(&skipped, "chrome", "Chrome", "com.google.Chrome");
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs[0].browser_id, "chrome");
        assert_eq!(tabs[0].bundle_id, "com.google.Chrome");
        assert_eq!(tabs[0].window_index, 1);
        assert_eq!(tabs[0].tab_index, 1);
        assert!(!tabs[0].is_active);
        assert_eq!(tabs[0].title, title);
        assert!(tabs[0].title.contains('\t'));
        assert!(tabs[0].title.contains('|'));
        assert!(tabs[0].title.contains('标'));
        assert!(tabs[1].is_active);
        assert_eq!(tabs[1].title, "Tokio 中文");
        assert_eq!(tabs[1].url, "https://docs.rs/tokio");
        assert_eq!(tabs[2].window_index, 2);
        assert_eq!(tabs[2].tab_index, 1);
        assert!(!tabs[2].is_active);
    }

    #[test]
    fn parses_safari_tabs_of_window_output() {
        let title = "Safari\t当前|标签";
        let output = format!(
            "{}{}",
            record(1, 1, true, "https://www.apple.com/cn", title),
            record(2, 3, false, "https://developer.apple.com", "Developer"),
        );
        let tabs = parse_tab_list(&output, "safari", "Safari", "com.apple.Safari");
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].browser_id, "safari");
        assert_eq!(tabs[0].browser_name, "Safari");
        assert_eq!(tabs[0].bundle_id, "com.apple.Safari");
        assert!(tabs[0].is_active);
        assert_eq!(tabs[0].title, title);
        assert_eq!(tabs[1].window_index, 2);
        assert_eq!(tabs[1].tab_index, 3);
        assert!(!tabs[1].is_active);
        assert_eq!(tabs[1].title, "Developer");
    }

    #[test]
    fn parses_active_tab_and_ignores_blank_pages() {
        let parsed = parse_active_tab(
            "Tokio 中文\u{1f}https://docs.rs/tokio\n",
            "chrome",
            "Chrome",
            "com.google.Chrome",
        )
        .unwrap();
        assert_eq!(parsed.title, "Tokio 中文");
        assert_eq!(parsed.url, "https://docs.rs/tokio");
        assert_eq!(parsed.bundle_id, "com.google.Chrome");

        let piped = format!("A\tB|中文{FIELD_SEP}https://example.com/路径");
        let rich = parse_active_tab(&piped, "chrome", "Chrome", "com.google.Chrome").unwrap();
        assert_eq!(rich.title, "A\tB|中文");
        assert_eq!(rich.url, "https://example.com/路径");

        for blank in [
            "",
            "   \n",
            "空白\u{1f}about:blank",
            "空白\u{1f}About:Blank#blocked",
            "空白\u{1f}  ",
            "空白\u{1f}missing value",
            &record(1, 1, true, "about:blank", "New Tab"),
            &record(1, 1, true, "", "No URL"),
        ] {
            assert!(
                parse_active_tab(blank, "chrome", "Chrome", "com.google.Chrome").is_none(),
                "expected blank output to be ignored: {blank:?}"
            );
        }
    }

    #[test]
    fn rejects_zero_indexes_and_short_records() {
        let broken = format!(
            "0{FIELD_SEP}1{FIELD_SEP}1{FIELD_SEP}https://example.com{FIELD_SEP}ZeroWin{RECORD_SEP}\
             1{FIELD_SEP}0{FIELD_SEP}1{FIELD_SEP}https://example.com{FIELD_SEP}ZeroTab{RECORD_SEP}\
             not-enough"
        );
        assert!(parse_tab_list(&broken, "chrome", "Chrome", "com.google.Chrome").is_empty());

        let max_ok_url = format!("https://example.com/{}", "a".repeat(MAX_TAB_URL_BYTES - 20));
        assert_eq!(max_ok_url.len(), MAX_TAB_URL_BYTES);
        assert_eq!(sanitize_page_url(&max_ok_url), Some(max_ok_url.as_str()));
        let over_limit_url = format!("{max_ok_url}x");

        for bad_url in [
            "javascript:alert(1)",
            "JAVASCRIPT:void(0)",
            "vbscript:msgbox(1)",
            "VBSCRIPT:msgbox(1)",
            "https://example.com/\nheader-inject",
            "https://example.com/\0nul",
            "https://example.com/\x7fdel",
            over_limit_url.as_str(),
        ] {
            assert!(
                sanitize_page_url(bad_url).is_none(),
                "must reject {bad_url:?}"
            );
        }
        let long_cjk = "测试🚀".repeat(300);
        let sanitized = sanitize_tab_title(&format!("\r\n\x1b[31m\x07\x7f{long_cjk}\n"));
        assert_eq!(sanitized.chars().count(), MAX_TAB_TITLE_CHARS);
        assert!(sanitized.starts_with("[31m测试🚀"));
        assert!(!sanitized.contains(['\x1b', '\x07', '\x7f']));
    }
}
