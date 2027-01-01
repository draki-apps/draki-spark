use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::apps::AppIndex;
use crate::clipboard::ClipboardStore;
use crate::context_provider::{ContextProviderRegistry, FrontmostAppRef};
use crate::context_rank::detect_summon_context;
use crate::ocr::{
    capture_screen_region_png, ocr_backend_available, png_dimensions, recognize_text_async,
    recognize_text_from_image,
};
use crate::permissions::{
    PermissionState, list_os_permissions, missing_required_os_permissions,
    probe_os_permissions_with_consumers, request_os_permission,
};
use crate::stores::{MarkEntry, MarkKind, MarkStore};

use super::*;

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn apps_hook_returns_fixture_apps_without_os_scan() {
    let fixture = BddFixture {
        apps: Some(vec![
            FixtureApp {
                name: "Fixture Terminal".to_owned(),
                path: "/opt/apps/FixtureTerminal.app".to_owned(),
                bundle_id: Some("org.example.terminal".to_owned()),
                is_setting: false,
                keywords: vec!["shell".to_owned(), "cli".to_owned()],
            },
            FixtureApp {
                name: "Fixture Browser".to_owned(),
                path: "/opt/apps/FixtureBrowser.app".to_owned(),
                bundle_id: Some("org.example.browser".to_owned()),
                is_setting: false,
                keywords: vec!["web".to_owned()],
            },
        ]),
        ..BddFixture::default()
    };

    with_test_fixture(fixture, || {
        let index = AppIndex::scan_system();
        assert_eq!(index.entries().len(), 2);
        assert_eq!(index.entries()[0].name, "Fixture Terminal");
        assert_eq!(index.entries()[1].name, "Fixture Browser");
        let hits = index.search("shell", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Fixture Terminal");
    });
    assert!(SCOPED_FIXTURE.with(|slot| slot.borrow().is_none()));
}

#[test]
fn permissions_hook_is_deterministic_across_platforms() {
    let mut perms = BTreeMap::new();
    perms.insert("accessibility".to_owned(), "missing".to_owned());
    perms.insert("screen_recording".to_owned(), "granted".to_owned());
    perms.insert("full_disk_access".to_owned(), "denied".to_owned());
    let runtime = Arc::new(BddFixtureRuntime::new(BddFixture {
        os_permissions: Some(perms),
        ..BddFixture::default()
    }));

    with_test_fixture(Arc::clone(&runtime), || {
        assert_eq!(
            runtime.permission_state("accessibility"),
            Some(PermissionState::Missing)
        );
        assert_eq!(
            runtime.permission_state("screen_recording"),
            Some(PermissionState::Granted)
        );
        assert_eq!(
            runtime.permission_state("full_disk_access"),
            Some(PermissionState::Missing)
        );
        let cards = list_os_permissions();
        assert_eq!(cards.len(), 4);
        assert_eq!(cards[0].id, "accessibility");
        assert_eq!(cards[0].status, PermissionState::Missing);

        let mut consumers = HashMap::new();
        consumers.insert(
            "accessibility".to_owned(),
            vec!["Window Switcher".to_owned()],
        );
        let overlaid = probe_os_permissions_with_consumers(&consumers);
        assert_eq!(overlaid[0].features_en, "Window Switcher");

        let missing = missing_required_os_permissions(&[
            "screen_recording".to_owned(),
            "accessibility".to_owned(),
            "full_disk_access".to_owned(),
        ]);
        let missing_ids: Vec<&str> = missing.iter().map(|card| card.id.as_str()).collect();
        assert_eq!(missing_ids, vec!["accessibility", "full_disk_access"]);

        let reply = request_os_permission("accessibility").unwrap();
        assert!(reply.contains("Accessibility"));
        let err = request_os_permission("nonexistent").unwrap_err();
        assert!(
            err.to_string().contains("unknown permission `nonexistent`"),
            "unexpected error: {err}"
        );
    });

    assert_eq!(
        runtime.recorded_actions(),
        vec![RecordedAction::RequestPermission {
            permission_id: "accessibility".to_owned(),
        }]
    );
}

#[tokio::test]
async fn context_provider_and_summon_context_use_fixture_deterministically() {
    let fixture = BddFixture {
        active_context: Some(FixtureContext {
            frontmost_pid: Some(4242),
            frontmost_app: Some("Code Editor".to_owned()),
            frontmost_bundle_id: Some("org.example.editor".to_owned()),
            active_dir: Some("/workspace/repo".to_owned()),
            selected_files: vec!["/workspace/repo/README.md".to_owned()],
            text_field_focused: true,
            active_browser_tab: None,
        }),
        ..BddFixture::default()
    };

    with_test_fixture_async(fixture, async {
        let registry = Arc::new(ContextProviderRegistry::with_defaults());
        let app = FrontmostAppRef {
            pid: None,
            bundle_id: None,
            name: None,
        };
        assert_eq!(registry.matching_provider_id(&app), Some("bdd-fixture"));
        let sync_ctx = registry.probe(&app).expect("fixture active context");
        assert_eq!(sync_ctx.provider_id, "bdd-fixture");
        assert_eq!(sync_ctx.source_app, "Code Editor");
        assert_eq!(sync_ctx.source_bundle_id, "org.example.editor");
        assert_eq!(sync_ctx.source_pid, Some(4242));
        assert_eq!(
            sync_ctx.active_dir.as_deref(),
            Some(Path::new("/workspace/repo"))
        );
        assert_eq!(
            sync_ctx.selected_files,
            vec![PathBuf::from("/workspace/repo/README.md")]
        );

        let async_ctx = Arc::clone(&registry)
            .probe_async(app, Duration::from_millis(50))
            .await
            .expect("async fixture context");
        assert_eq!(async_ctx, sync_ctx);

        let summon = detect_summon_context().await;
        assert!(summon.focused_in_text_input);
        assert_eq!(summon.frontmost_app.as_deref(), Some("Code Editor"));
    })
    .await;
}

#[tokio::test]
async fn ocr_clipboard_seed_and_marks_seed_work_in_fixture_mode() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = BddFixture {
        ocr_text: Some("Recognized Invoice #42".to_owned()),
        clipboard_seed: vec!["alpha clip".to_owned(), "beta clip".to_owned()],
        marks_seed: vec![MarkEntry {
            slot: 'W',
            label: "Workspace".to_owned(),
            kind: MarkKind::Dir,
            target: "/workspace".to_owned(),
            icon_key: "folder".to_owned(),
            pinned_at_ms: 100,
        }],
        ..BddFixture::default()
    };

    with_test_fixture_async(fixture, async {
        assert!(ocr_backend_available());
        let text = recognize_text_from_image(Path::new("virtual.png")).unwrap();
        assert_eq!(text, "Recognized Invoice #42");
        let async_text =
            recognize_text_async(PathBuf::from("virtual.png"), CancellationToken::new())
                .await
                .unwrap();
        assert_eq!(async_text, "Recognized Invoice #42");

        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert_eq!(
            recognize_text_async(PathBuf::from("virtual.png"), cancelled.clone())
                .await
                .unwrap(),
            ""
        );
        assert!(
            capture_screen_region_png(cancelled)
                .await
                .unwrap()
                .is_none()
        );

        let captured = TempFileGuard(
            capture_screen_region_png(CancellationToken::new())
                .await
                .unwrap()
                .expect("synthetic capture png"),
        );
        let bytes = std::fs::read(&captured.0).unwrap();
        assert_eq!(png_dimensions(&bytes), Some((1, 1)));

        let clipboard = ClipboardStore::open_in_memory().unwrap();
        assert_eq!(clipboard.count().unwrap(), 2);
        let hits = clipboard.search("beta", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "beta clip");
        assert_eq!(hits[0].subtitle, "BDD Fixture");
        assert_eq!(hits[0].preview_text.as_deref(), Some("beta clip"));

        let mut marks = MarkStore::load(dir.path());
        assert_eq!(marks.len(), 1);
        assert_eq!(marks.get('w').unwrap().target, "/workspace");
        marks.remove('w');
        marks.save(dir.path()).unwrap();
        assert!(MarkStore::load(dir.path()).is_empty());
    })
    .await;
}
