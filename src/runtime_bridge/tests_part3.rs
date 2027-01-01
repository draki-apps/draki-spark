#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use spark_core::{
    ActiveContext, ClipboardStore, ContextProviderRegistry, ControlChoice, FilePreview,
    FrontmostAppRef, ItemAction, ItemControl, ItemKind, NamedAction, PluginActionOutcome,
    SearchItem, SummonContext, TriggerBadge,
};

use super::activate::*;
use super::browse::*;
use super::buffer::*;
use super::catalog::*;
use super::clipboard::*;
use super::launcher::*;
use super::mapping::*;
use super::pasteboard::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::tests_support::*;
use super::triggers::*;
use super::types::*;
#[test]
fn hash_zip_and_top_triggers_use_distinct_pills() {
    for (keyword, kind, label) in [
        ("hash", "hash", "Hash"),
        ("b64", "hash", "Hash"),
        ("zip", "archive", "Archive"),
        ("top", "top", "Processes"),
    ] {
        let badge = TriggerBadge {
            kind: spark_core::TriggerKind::Plugin,
            keyword: keyword.to_string(),
            label: "Plugin Name".to_string(),
            icon_key: "plugin".to_string(),
            accent_hex: "#000000".to_string(),
            placeholder: "placeholder".to_string(),
        };
        let (resolved, resolved_label, resolved_keyword, _) = trigger_fields(Some(badge));
        assert_eq!(resolved, kind);
        assert_eq!(resolved_label, label);
        assert_eq!(resolved_keyword, keyword);
    }
    let (kind, label, keyword, _) = presented_trigger("b64 hello", None);
    assert_eq!(kind, "hash");
    assert_eq!(label, "Hash");
    assert_eq!(keyword, "b64");
    let (kind, label, _, _) = presented_trigger("zip notes", None);
    assert_eq!(kind, "archive");
    assert_eq!(label, "Archive");
    let (kind, label, _, _) = presented_trigger("top cpu", None);
    assert_eq!(kind, "top");
    assert_eq!(label, "Processes");
}
#[test]
fn builtin_provider_triggers_use_distinct_pills() {
    for (keyword, kind, label) in [
        ("port", "port", "Ports"),
        ("tab", "tabs", "Tabs"),
        ("qr", "qr", "QR Code"),
        ("dk", "docker", "Docker"),
        ("k8s", "k8s", "Kubernetes"),
        ("ssh", "ssh", "SSH"),
        ("crate", "crates", "Crates"),
        ("npm", "npm", "npm"),
        ("clip", "clip", "Clipper"),
        ("otp", "otp", "2FA / Secrets"),
        ("jwt", "jwt", "JWT / Cert"),
        ("img", "image", "Image & Scan"),
        ("pdf", "pdf", "PDF"),
        ("ocr", "ocr", "OCR & QR"),
    ] {
        let badge = TriggerBadge {
            kind: spark_core::TriggerKind::Plugin,
            keyword: keyword.to_string(),
            label: "Plugin Name".to_string(),
            icon_key: "plugin".to_string(),
            accent_hex: "#000000".to_string(),
            placeholder: "placeholder".to_string(),
        };
        let (resolved, resolved_label, resolved_keyword, placeholder) = trigger_fields(Some(badge));
        assert_eq!(resolved, kind, "{keyword}");
        assert_eq!(resolved_label, label, "{keyword}");
        assert_eq!(resolved_keyword, keyword);
        assert_eq!(placeholder, "placeholder");
        let (bare_kind, bare_label, bare_keyword, bare_placeholder) =
            presented_trigger(&format!("{keyword} sample"), None);
        assert_eq!(bare_kind, kind, "{keyword}");
        assert_eq!(bare_label, label, "{keyword}");
        assert_eq!(bare_keyword, keyword);
        assert!(!bare_placeholder.is_empty(), "{keyword}");
    }
    assert!(presented_trigger("hello", None).0 == "none");
}
#[test]
fn non_browser_summon_clears_stale_browser_context() {
    use spark_core::{AsyncPluginProvider, QueryContext};

    use tokio_util::sync::CancellationToken;

    let _guard = launcher_test_guard();
    let runtime = install();
    let hub = std::sync::Arc::clone(&runtime.hub);
    hub.set_active_browser_context(
        Some("com.apple.Safari".to_string()),
        Some(spark_plugins_builtin::ActiveBrowserTab {
            browser_id: "safari".to_string(),
            browser_name: "Safari".to_string(),
            bundle_id: "com.apple.Safari".to_string(),
            title: "Spark Tab".to_string(),
            url: "https://example.com/spark-tab".to_string(),
        }),
    );
    let finder = crate::window_focus::FrontmostApp {
        pid: 4,
        bundle_id: Some("com.apple.finder".to_string()),
        name: Some("Finder".to_string()),
    };
    queue_browser_context(&runtime, Some(&finder));
    assert!(lock_mutex(&runtime.pending_browser).is_none());
    let items = runtime.tokio.block_on(async move {
        tokio::time::timeout(
            Duration::from_secs(5),
            AsyncPluginProvider::query(
                hub.as_ref(),
                QueryContext {
                    generation: 1,
                    raw_query: "clip ".to_string(),
                    trigger: Some("clip".to_string()),
                    terms: String::new(),
                    limit: 8,
                },
                CancellationToken::new(),
            ),
        )
        .await
        .expect("clip query")
    });
    assert!(items.iter().any(|item| item.id == "web-clipper:hint"));
    assert!(items.iter().all(|item| item.id != "web-clipper:clean-url"));
    queue_browser_context(&runtime, None);
}
#[test]
fn activating_a_placeholder_snippet_returns_fill_fields() {
    let _guard = launcher_test_guard();
    let runtime = install();
    let name = format!("Fill Probe {}", std::process::id());
    let created = runtime
        .hub
        .upsert_snippet(
            None,
            name.clone(),
            vec!["fillprobe".to_string()],
            "Hello ${1:Name} / ${2:Topic}".to_string(),
        )
        .expect("create snippet");
    let saved = created
        .iter()
        .find(|snippet| snippet.name == name)
        .expect("saved snippet");
    let feedback = runtime.snippet_fill_feedback(&saved.id);
    assert!(feedback.toast.is_empty());
    assert!(!feedback.refresh);
    assert_eq!(feedback.snippet_fill_name, name);
    assert_eq!(feedback.snippet_fill_body, "Hello ${1:Name} / ${2:Topic}");
    assert_eq!(feedback.snippet_fill_fields.len(), 2);
    assert_eq!(feedback.snippet_fill_fields[0].index, 1);
    assert_eq!(feedback.snippet_fill_fields[0].label, "Name");
    assert_eq!(feedback.snippet_fill_fields[0].value, "Name");
    assert_eq!(feedback.snippet_fill_fields[1].label, "Topic");
    assert_eq!(feedback.snippet_fill_fields[1].value, "Topic");
    let missing = runtime.snippet_fill_feedback("missing-snippet");
    assert_eq!(missing.toast, "Snippet was not found");
    assert!(missing.snippet_fill_id.is_empty());
    runtime
        .hub
        .delete_snippet(&saved.id)
        .expect("delete snippet");
}
#[test]
fn vim_mode_preference_defaults_on_and_roundtrips_without_dropping_keys() {
    let _guard = launcher_test_guard();
    let path = spark_config_dir().join("preferences.json");
    let _ = std::fs::remove_file(&path);
    assert!(load_vim_mode());
    std::fs::create_dir_all(spark_config_dir()).unwrap();
    std::fs::write(&path, br#"{"theme":"dark"}"#).unwrap();
    assert!(load_vim_mode());
    save_vim_mode(false).unwrap();
    assert!(!load_vim_mode());
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["theme"], "dark");
    assert_eq!(saved["vim_mode"], false);
    save_vim_mode(true).unwrap();
    assert!(load_vim_mode());
}
#[test]
fn yank_selected_value_picks_path_url_result_or_text() {
    let file = yank_selected_value(&YankSource {
        kind: "file",
        title: "notes",
        subtitle: "txt",
        path: "/tmp/notes.txt",
        preview_text: "ignore preview path",
        badge: "",
        icon_key: "file",
    })
    .unwrap();
    assert_eq!(file.text, "/tmp/notes.txt");
    assert_eq!(file.toast, "Copied path");
    let web = yank_selected_value(&YankSource {
        kind: "web",
        title: "Search",
        subtitle: "https://example.com/?q=rust",
        path: "",
        preview_text: "",
        badge: "",
        icon_key: "web",
    })
    .unwrap();
    assert_eq!(web.toast, "Copied URL");
    assert!(web.text.contains("example.com"));
    let calc = yank_selected_value(&YankSource {
        kind: "calc",
        title: "4",
        subtitle: "2+2 = 4",
        path: "",
        preview_text: "",
        badge: "",
        icon_key: "calc",
    })
    .unwrap();
    assert_eq!(calc.text, "4");
    assert_eq!(calc.toast, "Copied result");
    let clip = yank_selected_value(&YankSource {
        kind: "clipboard",
        title: "Hello",
        subtitle: "Clipboard",
        path: "/tmp/should-not-win.png",
        preview_text: "Hello Spark",
        badge: "",
        icon_key: "clipboard",
    })
    .unwrap();
    assert_eq!(clip.text, "Hello Spark");
    assert_eq!(clip.toast, "Copied text");
    let snippet = yank_selected_value(&YankSource {
        kind: "plugin",
        title: "Sig",
        subtitle: "short",
        path: "",
        preview_text: "full snippet body",
        badge: "Snippet",
        icon_key: "snippet",
    })
    .unwrap();
    assert_eq!(snippet.text, "full snippet body");
    assert_eq!(snippet.toast, "Copied text");
}
#[test]
fn preview_snapshot_propagates_rich_file_fields() {
    let preview = spark_core::FilePreview {
        path: "/tmp/clip.png".to_string(),
        name: "clip.png".to_string(),
        kind: "image".to_string(),
        language: String::new(),
        summary: "1920 × 1080".to_string(),
        markdown: String::new(),
        entries: Vec::new(),
        truncated: false,
        image_path: "/tmp/cache/clip.png".to_string(),
        width: 1920,
        height: 1080,
        page: 2,
        page_count: 12,
        duration_ms: 16_000,
    };
    let snapshot = PreviewSnapshot::from_core(preview);
    assert!(!snapshot.stale);
    assert_eq!(snapshot.image_path, "/tmp/cache/clip.png");
    assert_eq!(snapshot.width, 1920);
    assert_eq!(snapshot.height, 1080);
    assert_eq!(snapshot.page, 2);
    assert_eq!(snapshot.page_count, 12);
    assert_eq!(snapshot.duration_ms, 16_000);
    let stale = PreviewSnapshot::stale();
    assert!(stale.stale);
    assert!(stale.image_path.is_empty());
    assert_eq!(stale.width, 0);
    assert_eq!(stale.height, 0);
    assert_eq!(stale.page, 0);
    assert_eq!(stale.page_count, 0);
    assert_eq!(stale.duration_ms, 0);
}
