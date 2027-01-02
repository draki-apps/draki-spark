use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use super::*;
use crate::model::ItemAction;

fn sample(id: &str, state: PermissionState, features: &str) -> OsPermissionStatus {
    OsPermissionStatus {
        id: id.to_string(),
        title_en: "Accessibility".to_string(),
        title_zh: "辅助功能".to_string(),
        description_en: "Required for window tiling.".to_string(),
        description_zh: "窗口管理必需。".to_string(),
        features_en: features.to_string(),
        features_zh: features.to_string(),
        status: state,
        settings_url: String::new(),
    }
}

#[test]
fn lists_permission_cards_with_bilingual_metadata() {
    let cards = list_os_permissions();
    assert!(!cards.is_empty());
    for card in &cards {
        assert!(!card.id.is_empty());
        assert!(!card.title_en.is_empty());
        assert!(!card.title_zh.is_empty());
        assert!(!card.description_en.is_empty());
        assert!(!card.description_zh.is_empty());
        assert!(!card.features_en.is_empty());
        assert!(!card.features_zh.is_empty());
        assert!(!card.features_en.contains("wm · win · menu"));
    }
    #[cfg(target_os = "macos")]
    {
        let ids: Vec<_> = cards.iter().map(|card| card.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "accessibility",
                "automation",
                "full_disk_access",
                "screen_recording"
            ]
        );
    }
}

#[test]
fn unknown_permission_returns_error() {
    assert!(request_os_permission("does-not-exist").is_err());
}

#[test]
fn consumers_replace_features_only_when_the_key_is_present() {
    let mut cards = vec![
        sample(
            "accessibility",
            PermissionState::Missing,
            "Window control · Focus context",
        ),
        sample(
            "automation",
            PermissionState::Unknown,
            "Finder · Browser Tabs · Terminal",
        ),
    ];
    let mut consumers = HashMap::new();
    consumers.insert(
        "Accessibility".to_string(),
        vec![
            "Window Manager".to_string(),
            "  ".to_string(),
            "Menu Bar".to_string(),
        ],
    );
    consumers.insert("screen_recording".to_string(), vec!["   ".to_string()]);
    overlay_permission_consumers(&mut cards, &consumers);
    assert_eq!(cards[0].features_en, "Window Manager · Menu Bar");
    assert_eq!(cards[0].features_zh, "Window Manager · Menu Bar");
    assert_eq!(cards[1].features_en, "Finder · Browser Tabs · Terminal");
    assert!(!cards[0].features_en.contains("wm"));
}

#[test]
fn probe_uses_consumer_names_and_keeps_absent_defaults() {
    invalidate_os_permission_cache();
    let baseline = probe_os_permissions_with_consumers(&HashMap::new());
    let first = baseline.first().expect("permission card");
    let mut consumers = HashMap::new();
    consumers.insert(
        first.id.clone(),
        vec!["Alpha".to_string(), "Beta".to_string()],
    );
    let overlaid = probe_os_permissions_with_consumers(&consumers);
    let updated = overlaid
        .iter()
        .find(|card| card.id == first.id)
        .expect("updated card");
    assert_eq!(updated.features_en, "Alpha · Beta");
    assert_eq!(updated.features_zh, "Alpha · Beta");
    if let Some(other) = baseline.iter().find(|card| card.id != first.id) {
        let kept = overlaid
            .iter()
            .find(|card| card.id == other.id)
            .expect("untouched card");
        assert_eq!(kept.features_en, other.features_en);
    }
}

#[test]
fn missing_from_statuses_returns_only_missing_in_request_order() {
    let statuses = vec![
        sample("accessibility", PermissionState::Missing, "Window Manager"),
        sample("automation", PermissionState::Unknown, "Browser"),
        sample("screen_recording", PermissionState::Granted, "OCR"),
    ];
    let missing = missing_from_statuses(
        &[
            "screen_recording".to_string(),
            " accessibility ".to_string(),
            "automation".to_string(),
            "nope".to_string(),
            String::new(),
        ],
        &statuses,
    );
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].id, "accessibility");
    assert_eq!(missing[0].status, PermissionState::Missing);
    assert_eq!(PermissionState::Missing.as_str(), "denied");
}

#[test]
fn permission_cache_honors_ttl_and_invalidation() {
    let cache = cache::OsPermissionCache::new(Duration::from_millis(40));
    let loads = AtomicU64::new(0);
    let hit = || {
        let next = loads.fetch_add(1, Ordering::SeqCst) + 1;
        vec![format!("probe-{next}")]
    };
    assert_eq!(cache.get_or_load(&hit), vec!["probe-1".to_string()]);
    assert_eq!(cache.get_or_load(&hit), vec!["probe-1".to_string()]);
    assert_eq!(loads.load(Ordering::SeqCst), 1);
    cache.invalidate();
    assert_eq!(cache.get_or_load(&hit), vec!["probe-2".to_string()]);
    thread::sleep(Duration::from_millis(50));
    assert_eq!(cache.get_or_load(&hit), vec!["probe-3".to_string()]);
    assert_eq!(loads.load(Ordering::SeqCst), 3);
    invalidate_os_permission_cache();
    let _ = probe_os_permissions_with_consumers(&HashMap::new());
}

#[test]
fn guidance_item_is_a_one_click_permission_card() {
    let perm = sample("accessibility", PermissionState::Missing, "Window Manager");
    let en = permission_guidance_item("window-manager", "Window Manager", &perm, false);
    assert_eq!(en.id, "permission-guide:window-manager:accessibility");
    assert_eq!(en.kind, ItemKind::SystemCommand);
    assert_eq!(en.icon_key, "shield");
    assert_eq!(en.badge.as_deref(), Some("Permission"));
    assert_eq!(en.score, 95_000);
    assert_eq!(en.title, "Grant Accessibility for Window Manager");
    assert!(en.subtitle.ends_with("Press Enter to open System Settings"));
    assert!(matches!(
        en.primary_action,
        ItemAction::RequestOsPermission { permission_id } if permission_id == "accessibility"
    ));

    let zh = permission_guidance_item("window-manager", "Window Manager", &perm, true);
    assert_eq!(zh.title, "授予「辅助功能」权限以使用Window Manager");
    assert_eq!(zh.badge.as_deref(), Some("需要权限"));
    assert!(zh.subtitle.contains("按回车打开系统设置"));

    let locked = sample("screen_recording", PermissionState::Missing, "OCR");
    let other = permission_guidance_item("ocr", "Screen OCR", &locked, false);
    assert_eq!(other.icon_key, "lock");
}

#[test]
fn linux_and_windows_diagnostics_probe_helpers_without_macos_tcc_copy() {
    assert!(diagnostics::is_wayland_session(Some(" WAYLAND "), None));
    assert!(diagnostics::is_wayland_session(
        Some("x11"),
        Some("wayland-0")
    ));
    assert!(!diagnostics::is_wayland_session(Some("x11"), Some("   ")));
    assert!(!diagnostics::is_wayland_session(None, None));

    let linux_wayland = diagnostics::list_diagnostics_for_os("linux", true, |bin| {
        matches!(bin, "wtype" | "secret-tool" | "pdftoppm")
    });
    assert_eq!(linux_wayland.len(), 5);
    let by_id = |cards: &[OsPermissionStatus], id: &str| -> PermissionState {
        cards
            .iter()
            .find(|card| card.id == id)
            .expect("diagnostic card")
            .status
    };
    assert_eq!(
        by_id(&linux_wayland, "linux-text-injection"),
        PermissionState::Granted
    );
    assert_eq!(
        by_id(&linux_wayland, "linux-secret-tool"),
        PermissionState::Granted
    );
    assert_eq!(
        by_id(&linux_wayland, "linux-wmctrl"),
        PermissionState::Missing
    );
    assert_eq!(
        by_id(&linux_wayland, "linux-tesseract"),
        PermissionState::Missing
    );
    assert_eq!(
        by_id(&linux_wayland, "linux-preview-renderers"),
        PermissionState::Missing
    );
    for card in &linux_wayland {
        assert!(!card.description_en.contains("macOS"));
        assert!(!card.description_zh.contains("macOS"));
    }

    let linux_x11 = diagnostics::list_diagnostics_for_os("linux", false, |bin| {
        matches!(bin, "xdotool" | "pdftoppm" | "rsvg-convert")
    });
    assert_eq!(
        by_id(&linux_x11, "linux-text-injection"),
        PermissionState::Granted
    );
    assert_eq!(
        by_id(&linux_x11, "linux-preview-renderers"),
        PermissionState::Granted
    );

    let windows = diagnostics::list_diagnostics_for_os("windows", false, |bin| {
        matches!(bin, "pwsh" | "explorer" | "cmdkey")
    });
    assert_eq!(windows.len(), 4);
    assert_eq!(
        by_id(&windows, "windows-shell-host"),
        PermissionState::Granted
    );
    assert_eq!(
        by_id(&windows, "windows-powershell-winrt"),
        PermissionState::Granted
    );
    assert_eq!(
        by_id(&windows, "windows-credential-vault"),
        PermissionState::Granted
    );
    assert_eq!(
        by_id(&windows, "windows-pdf-renderer"),
        PermissionState::Missing
    );
    let win_missing = diagnostics::list_diagnostics_for_os("windows", false, |_| false);
    assert!(
        win_missing
            .iter()
            .all(|card| card.status == PermissionState::Missing)
    );
    let win_alt = diagnostics::list_diagnostics_for_os("windows", false, |bin| {
        matches!(bin, "powershell" | "cmd")
    });
    assert_eq!(
        by_id(&win_alt, "windows-shell-host"),
        PermissionState::Granted
    );
    assert_eq!(
        by_id(&win_alt, "windows-powershell-winrt"),
        PermissionState::Granted
    );
    for card in windows.iter().chain(&win_missing) {
        assert!(!card.description_en.contains("macOS"));
        assert!(!card.description_zh.contains("macOS"));
    }
}

#[test]
fn executable_probe_checks_paths_pathext_permissions_and_rejects_directories() {
    let temp = tempfile::tempdir().expect("temp dir");
    let dir = temp.path().to_path_buf();
    let fake_bin = dir.join("wtype.exe");
    std::fs::write(&fake_bin, b"#!/bin/sh\nexit 0\n").expect("write fake helper");
    std::fs::create_dir(dir.join("dir-collision")).expect("mkdir collision");
    let non_exec = dir.join("plain-file");
    std::fs::write(&non_exec, b"not executable").expect("write plain file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake_bin, std::fs::Permissions::from_mode(0o755))
            .expect("chmod +x");
        std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o644))
            .expect("chmod -x");
        assert!(!diagnostics::has_executable_in_paths(
            "plain-file",
            std::slice::from_ref(&dir),
            &[],
        ));
    }
    let pathext = vec![".exe".to_string(), "  ".to_string()];
    assert!(diagnostics::has_executable_in_paths(
        "wtype",
        std::slice::from_ref(&dir),
        &pathext,
    ));
    assert!(!diagnostics::has_executable_in_paths(
        "  ",
        std::slice::from_ref(&dir),
        &pathext,
    ));
    assert!(!diagnostics::has_executable_in_paths(
        "dir-collision",
        std::slice::from_ref(&dir),
        &pathext,
    ));
    assert!(!diagnostics::has_executable_in_paths(
        "missing-helper",
        std::slice::from_ref(&dir),
        &pathext,
    ));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn non_macos_required_permissions_never_block_and_request_explains_platform() {
    let missing = missing_required_os_permissions(&["accessibility".to_string()]);
    assert!(missing.is_empty());
    let err = request_os_permission("accessibility").unwrap_err();
    assert!(
        err.to_string()
            .contains("does not require macOS privacy approval")
    );
}
