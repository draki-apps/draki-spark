use std::sync::Arc;

use spark_core::bdd_fixture::{
    BddFixture, BddFixtureRuntime, FixtureBrowserTab, FixtureContext, RecordedAction,
    with_test_fixture,
};
use spark_plugin_sdk::browser_config::{BrowserSourceStore, EnabledBrowsers};

use crate::{
    focus_browser_tab, list_open_tabs, probe_active_tab_for_app, read_active_tab_page_html,
};

fn browser_sources(enabled_ids: &[&str]) -> (tempfile::TempDir, EnabledBrowsers) {
    let dir = tempfile::tempdir().unwrap();
    let store = BrowserSourceStore::new(dir.path());
    for id in [
        "chrome", "arc", "brave", "edge", "vivaldi", "safari", "firefox",
    ] {
        store.set_enabled(id, enabled_ids.contains(&id)).unwrap();
    }
    let snapshot = store.snapshot();
    (dir, snapshot)
}

#[test]
fn bdd_fixture_lists_reads_html_flips_active_and_rejects_bad_targets() {
    let (_dir, enabled) = browser_sources(&["chrome"]);

    let runtime = Arc::new(BddFixtureRuntime::new(BddFixture {
        browser_tabs: Some(vec![
            FixtureBrowserTab {
                browser: "chrome".to_owned(),
                window_id: 1,
                tab_index: 1,
                title: "Rust Docs".to_owned(),
                url: "https://doc.rust-lang.org".to_owned(),
                active: true,
                html: Some("<main><h1>Rust</h1></main>".to_owned()),
            },
            FixtureBrowserTab {
                browser: "Google Chrome".to_owned(),
                window_id: 1,
                tab_index: 2,
                title: "Crates".to_owned(),
                url: "https://crates.io".to_owned(),
                active: false,
                html: Some("<main><h1>Crates</h1></main>".to_owned()),
            },
            FixtureBrowserTab {
                browser: "safari".to_owned(),
                window_id: 1,
                tab_index: 1,
                title: "Disabled Browser".to_owned(),
                url: "https://apple.com".to_owned(),
                active: true,
                html: Some("<p>hidden</p>".to_owned()),
            },
        ]),
        ..BddFixture::default()
    }));

    with_test_fixture(Arc::clone(&runtime), || {
        let tabs = list_open_tabs(enabled);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].tab_index, 1);
        assert!(tabs[0].is_active);
        assert_eq!(tabs[1].tab_index, 2);
        assert!(!tabs[1].is_active);

        let active = probe_active_tab_for_app(Some("com.google.Chrome"), None).unwrap();
        assert_eq!(active.url, "https://doc.rust-lang.org");

        let page = read_active_tab_page_html(enabled, Some("com.google.Chrome"), None).unwrap();
        assert_eq!(page.title, "Rust Docs");
        assert_eq!(page.html, "<main><h1>Rust</h1></main>");
        assert!(read_active_tab_page_html(enabled, Some("com.apple.Safari"), None).is_none());

        // Failed focus attempts must return errors and record zero actions.
        let disabled_err = focus_browser_tab(enabled, "com.apple.Safari", 1, 1).unwrap_err();
        assert!(disabled_err.to_string().contains("disabled"));
        let zero_win = focus_browser_tab(enabled, "com.google.Chrome", 0, 1).unwrap_err();
        assert!(zero_win.to_string().contains("invalid"));
        let zero_tab = focus_browser_tab(enabled, "com.google.Chrome", 1, 0).unwrap_err();
        assert!(zero_tab.to_string().contains("invalid"));
        let missing_tab = focus_browser_tab(enabled, "com.google.Chrome", 1, 99).unwrap_err();
        assert!(missing_tab.to_string().contains("not found"));
        assert!(runtime.recorded_actions().is_empty());

        focus_browser_tab(enabled, "com.google.Chrome", 1, 2).unwrap();

        // Re-listing tabs must reflect tab 2 becoming active and tab 1 deactivating.
        let updated_tabs = list_open_tabs(enabled);
        let tab1 = updated_tabs.iter().find(|tab| tab.tab_index == 1).unwrap();
        let tab2 = updated_tabs.iter().find(|tab| tab.tab_index == 2).unwrap();
        assert!(!tab1.is_active);
        assert!(tab2.is_active);

        let updated = probe_active_tab_for_app(Some("com.google.Chrome"), None).unwrap();
        assert_eq!(updated.url, "https://crates.io");
        let updated_page =
            read_active_tab_page_html(enabled, Some("com.google.Chrome"), None).unwrap();
        assert_eq!(updated_page.title, "Crates");
        assert_eq!(updated_page.html, "<main><h1>Crates</h1></main>");

        // Wildcard (None, None) HTML lookup uses the active enabled fixture tab.
        let wildcard = read_active_tab_page_html(enabled, None, None).unwrap();
        assert_eq!(wildcard.title, "Crates");
        assert_eq!(wildcard.html, "<main><h1>Crates</h1></main>");
    });

    assert_eq!(
        runtime.recorded_actions(),
        vec![RecordedAction::FocusBrowserTab {
            browser: "Google Chrome".to_owned(),
            window_id: 1,
            tab_index: 2,
            url: "https://crates.io".to_owned(),
        }]
    );
}

#[test]
fn bdd_fixture_active_context_tab_fallback_and_wildcard_html() {
    let (_dir, enabled) = browser_sources(&["arc"]);
    let fixture = BddFixture {
        active_context: Some(FixtureContext {
            active_browser_tab: Some(FixtureBrowserTab {
                browser: "arc".to_owned(),
                window_id: 0,
                tab_index: 0,
                title: "Design Spec".to_owned(),
                url: "https://spec.example.org".to_owned(),
                active: true,
                html: Some("<article>Spec Body</article>".to_owned()),
            }),
            ..FixtureContext::default()
        }),
        ..BddFixture::default()
    };

    with_test_fixture(fixture, || {
        let probed = probe_active_tab_for_app(None, Some("Arc")).unwrap();
        assert_eq!(probed.browser_id, "arc");
        assert_eq!(probed.title, "Design Spec");
        assert_eq!(probed.url, "https://spec.example.org");

        let wildcard = read_active_tab_page_html(enabled, None, None).unwrap();
        assert_eq!(wildcard.title, "Design Spec");
        assert_eq!(wildcard.html, "<article>Spec Body</article>");

        // Unrelated browser does not borrow Arc's active tab.
        assert!(probe_active_tab_for_app(Some("com.google.Chrome"), None).is_none());
    });
}
