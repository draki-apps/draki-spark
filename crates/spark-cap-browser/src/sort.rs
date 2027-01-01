//! Ordering for open tabs. Frontmost browsers come first; windows stay in place.

use crate::catalog::BrowserTab;

/// Sorts tabs for display.
///
/// The frontmost bundle (when known) is grouped first. Inside a browser, order is
/// window index then tab index. The sort is stable for equal keys.
pub fn sort_open_tabs(tabs: &mut [BrowserTab], frontmost_bundle: Option<&str>) {
    let front = frontmost_bundle
        .map(str::trim)
        .filter(|value| !value.is_empty());
    tabs.sort_by(|left, right| {
        let left_front = front.is_some_and(|id| left.bundle_id.eq_ignore_ascii_case(id));
        let right_front = front.is_some_and(|id| right.bundle_id.eq_ignore_ascii_case(id));
        right_front
            .cmp(&left_front)
            .then(left.window_index.cmp(&right.window_index))
            .then(left.tab_index.cmp(&right.tab_index))
            .then(left.browser_id.cmp(&right.browser_id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(bundle: &str, browser: &str, window: u32, index: u32, active: bool) -> BrowserTab {
        BrowserTab {
            browser_id: browser.to_owned(),
            browser_name: browser.to_owned(),
            bundle_id: bundle.to_owned(),
            window_index: window,
            tab_index: index,
            title: format!("{browser}-{window}-{index}"),
            url: format!("https://example.com/{browser}/{window}/{index}"),
            is_active: active,
        }
    }

    #[test]
    fn frontmost_browser_sorts_ahead_of_lower_windows() {
        let mut tabs = vec![
            tab("com.apple.Safari", "safari", 1, 1, true),
            tab("com.google.Chrome", "chrome", 2, 1, false),
            tab("com.google.Chrome", "chrome", 1, 2, true),
            tab("com.apple.Safari", "safari", 1, 2, false),
        ];
        sort_open_tabs(&mut tabs, Some("  COM.GOOGLE.CHROME "));
        let order: Vec<_> = tabs
            .iter()
            .map(|tab| (tab.browser_id.as_str(), tab.window_index, tab.tab_index))
            .collect();
        assert_eq!(
            order,
            vec![
                ("chrome", 1, 2),
                ("chrome", 2, 1),
                ("safari", 1, 1),
                ("safari", 1, 2),
            ]
        );
    }

    #[test]
    fn missing_frontmost_keeps_window_order() {
        let mut tabs = vec![
            tab("com.apple.Safari", "safari", 2, 1, true),
            tab("com.google.Chrome", "chrome", 1, 1, false),
        ];
        sort_open_tabs(&mut tabs, Some("   "));
        assert_eq!(tabs[0].browser_id, "chrome");
        assert_eq!(tabs[1].window_index, 2);
    }
}
