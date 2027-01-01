//! Parsers for the AppleScript record format. They never spawn a process.
#![cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]

use crate::catalog::{ActiveBrowserTab, BrowserTab};

pub(crate) const FIELD_SEP: char = '\u{1f}';
pub(crate) const RECORD_SEP: char = '\u{1e}';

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
        let url = url_raw.trim().to_owned();
        if url.is_empty() {
            continue;
        }
        tabs.push(BrowserTab {
            browser_id: browser_id.to_owned(),
            browser_name: browser_name.to_owned(),
            bundle_id: bundle_id.to_owned(),
            window_index,
            tab_index,
            title: trim_wrapping_newlines(title_raw).to_owned(),
            url,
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
    let url = url.trim();
    if !usable_page_url(url) {
        return None;
    }
    Some(ActiveBrowserTab {
        browser_id: browser_id.to_owned(),
        browser_name: browser_name.to_owned(),
        bundle_id: bundle_id.to_owned(),
        title: trim_wrapping_newlines(title).to_owned(),
        url: url.to_owned(),
    })
}

pub(crate) fn usable_page_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    lower != "missing value" && !lower.starts_with("about:blank")
}

fn is_active_marker(raw: &str) -> bool {
    matches!(raw.trim(), "1" | "true" | "yes" | "*" | "current")
}

fn trim_wrapping_newlines(text: &str) -> &str {
    text.trim_matches(['\r', '\n'])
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
            "0{FIELD_SEP}1{FIELD_SEP}1{FIELD_SEP}https://example.com{FIELD_SEP}Zero{RECORD_SEP}not-enough"
        );
        assert!(parse_tab_list(&broken, "chrome", "Chrome", "com.google.Chrome").is_empty());
    }
}
