use super::{
    CanonicalModifiers, HotkeyPlatform, HotkeySetupManager, OsConflictKind,
    detect_os_hotkey_conflict, normalize_shortcut_tokens, parse_shortcut_chord,
    validate_and_normalize_shortcut,
};

#[test]
fn modifier_aliases_normalize_consistently_across_macos_windows_and_linux() {
    // Token normalizer preserves downstream draki_runtime::Shortcut::parse contract.
    assert_eq!(
        normalize_shortcut_tokens(" win + alt + space "),
        "Super+alt+space"
    );
    assert_eq!(
        normalize_shortcut_tokens("Windows+Shift+K"),
        "Super+Shift+K"
    );
    assert_eq!(normalize_shortcut_tokens("Opt+Space"), "Alt+Space");
    assert_eq!(normalize_shortcut_tokens("Ctl+Shift+P"), "Ctrl+Shift+P");
    assert_eq!(normalize_shortcut_tokens("⌘+⌥+Space"), "Cmd+Alt+Space");
    assert_eq!(normalize_shortcut_tokens("⌃+⇧+K"), "Ctrl+Shift+K");
    assert_eq!(normalize_shortcut_tokens("Ctrl+Win"), "Ctrl+Win");
    assert_eq!(normalize_shortcut_tokens("   "), "");

    // CmdOrCtrl / Mod resolves to META on macOS and CTRL on Windows & Linux.
    let mac = parse_shortcut_chord("CmdOrCtrl+Shift+Space", HotkeyPlatform::Macos).unwrap();
    assert_eq!(
        mac.modifiers,
        CanonicalModifiers::META.union(CanonicalModifiers::SHIFT)
    );
    assert_eq!(mac.key, "Space");
    assert_eq!(mac.display_for(HotkeyPlatform::Macos), "Cmd+Shift+Space");

    let win = parse_shortcut_chord("CommandOrControl+Option+K", HotkeyPlatform::Windows).unwrap();
    assert_eq!(
        win.modifiers,
        CanonicalModifiers::CTRL.union(CanonicalModifiers::ALT)
    );
    assert_eq!(win.key, "K");
    assert_eq!(win.display_for(HotkeyPlatform::Windows), "Ctrl+Alt+K");

    let linux =
        parse_shortcut_chord("Mod+Alt+Space", HotkeyPlatform::Linux { wayland: true }).unwrap();
    assert_eq!(
        linux.modifiers,
        CanonicalModifiers::CTRL.union(CanonicalModifiers::ALT)
    );
    assert_eq!(
        linux.display_for(HotkeyPlatform::Linux { wayland: true }),
        "Ctrl+Alt+Space"
    );

    // Super / Meta / Cmd / Command / Win / Windows all map to META.
    for alias in ["Cmd", "Command", "Super", "Meta", "Win", "Windows", "⌘"] {
        let chord = format!("{alias}+Alt+Space");
        let parsed = parse_shortcut_chord(&chord, HotkeyPlatform::Windows).unwrap();
        assert_eq!(
            parsed.modifiers,
            CanonicalModifiers::META.union(CanonicalModifiers::ALT),
            "failed on `{chord}`"
        );
    }

    // Function keys F1..F12 may bind without a modifier; whitespace around `+` compacts cleanly.
    let (cleaned, f12) =
        validate_and_normalize_shortcut("  F12  ", HotkeyPlatform::Windows).unwrap();
    assert_eq!(cleaned, "F12");
    assert!(f12.is_function_key);
    assert!(f12.modifiers.is_empty());
}

#[test]
fn rejects_empty_control_char_modifier_only_duplicate_and_bare_typing_chords() {
    let invalid_chords = [
        "",
        "   ",
        "Alt+\0+Space",
        "Ctrl+\n+K",
        "Alt+\t+Space",
        "Cmd+\x1b+Space",
        "Ctrl+\u{007f}+A",
        "Ctrl+\u{0085}+A",
        "Ctrl",
        "Ctrl+Shift",
        "Win+Alt",
        "+Space",
        "Ctrl++Space",
        "Ctrl+Space+",
        "Space+Alt",
        "Ctrl+A+B",
        "Ctrl+Control+Space",
        "Alt+Option+Space",
        "Alt+Opt+Space",
        "Cmd+Super+Space",
        "Meta+Win+K",
        "CmdOrCtrl+Cmd+K",
        "CmdOrCtrl+Ctrl+K",
        "CmdOrCtrl+Super+K",
        "Ctrl+Win",
        "Ctrl+NotARealKey",
        "Ctrl+🎉",
        "A",
        "Space",
        "Enter",
        "Escape",
        "Backspace",
        "Tab",
        "/",
    ];
    for platform in [
        HotkeyPlatform::Macos,
        HotkeyPlatform::Windows,
        HotkeyPlatform::Linux { wayland: true },
        HotkeyPlatform::Linux { wayland: false },
    ] {
        for bad in invalid_chords {
            assert!(
                parse_shortcut_chord(bad, platform).is_err(),
                "expected `{bad:?}` to be rejected on {platform:?}"
            );
        }
    }

    // Oversized (> 128 bytes) shortcut strings are rejected cleanly.
    let huge = format!("Ctrl+{}", "A".repeat(200));
    assert!(parse_shortcut_chord(&huge, HotkeyPlatform::Macos).is_err());

    // Manager rejects invalid chords without overwriting saved state, and recovers tampered files.
    let dir = tempfile::tempdir().expect("tempdir");
    let mut mgr = HotkeySetupManager::load_for_platform(dir.path(), HotkeyPlatform::Macos);
    assert!(mgr.set_custom_hotkey("Alt+\0Space").is_err());
    assert!(mgr.set_custom_hotkey("Space").is_err());
    assert!(mgr.set_custom_hotkey("Ctrl+Control+K").is_err());
    assert_eq!(mgr.active_hotkey(), "Alt+Space");

    std::fs::write(
        dir.path().join("hotkey.json"),
        r#"{"active_hotkey":"Alt+\u0000Space","strategy":{"mode":"custom","shortcut":"Alt+\u0000Space"},"needs_onboarding":false,"spotlight_disabled_by_spark":false}"#,
    )
    .expect("write tampered");
    let recovered = HotkeySetupManager::load_for_platform(dir.path(), HotkeyPlatform::Macos);
    assert_eq!(recovered.active_hotkey(), "Alt+Space");
}

#[test]
fn detects_os_conflicts_across_macos_spotlight_windows_win_chords_and_linux_de() {
    // 1. macOS Spotlight (`Cmd+Space` and all aliases) & WindowServer chords.
    for cmd_space in [
        "Cmd+Space",
        "Command+Space",
        "Super+Space",
        "Meta+Space",
        "CmdOrCtrl+Space",
        "⌘+Space",
    ] {
        let hit = detect_os_hotkey_conflict(cmd_space, HotkeyPlatform::Macos)
            .unwrap_or_else(|| panic!("missing Spotlight conflict for `{cmd_space}`"));
        assert_eq!(hit.kind, OsConflictKind::MacosSpotlight);
    }
    assert_eq!(
        detect_os_hotkey_conflict("Cmd+Tab", HotkeyPlatform::Macos).map(|c| c.kind),
        Some(OsConflictKind::MacosSystem)
    );
    assert_eq!(
        detect_os_hotkey_conflict("Ctrl+Cmd+Q", HotkeyPlatform::Macos).map(|c| c.kind),
        Some(OsConflictKind::MacosSystem)
    );
    assert!(detect_os_hotkey_conflict("Alt+Space", HotkeyPlatform::Macos).is_none());
    assert!(detect_os_hotkey_conflict("Alt+Shift+Space", HotkeyPlatform::Macos).is_none());

    // 2. Windows kernel-locked (`Win+L`, `Ctrl+Alt+Delete`) & Explorer `Win+*` shortcuts.
    assert_eq!(
        detect_os_hotkey_conflict("Win+L", HotkeyPlatform::Windows).map(|c| c.kind),
        Some(OsConflictKind::WindowsKernelLocked)
    );
    assert_eq!(
        detect_os_hotkey_conflict("Ctrl+Alt+Delete", HotkeyPlatform::Windows).map(|c| c.kind),
        Some(OsConflictKind::WindowsKernelLocked)
    );
    for win_reserved in [
        "Win+Space",
        "Windows+R",
        "Super+E",
        "Win+D",
        "Win+V",
        "Win+S",
        "Win+Tab",
        "Win+1",
        "Win+ArrowLeft",
        "Win+Shift+S",
        "Alt+Tab",
        "Alt+F4",
        "Ctrl+Shift+Escape",
    ] {
        let hit = detect_os_hotkey_conflict(win_reserved, HotkeyPlatform::Windows)
            .unwrap_or_else(|| panic!("missing Windows conflict for `{win_reserved}`"));
        assert_eq!(hit.kind, OsConflictKind::WindowsExplorerReserved);
    }
    // Recommended Windows presets remain conflict-free.
    for safe_win in [
        "Alt+Space",
        "Ctrl+Space",
        "Win+Alt+Space",
        "CmdOrCtrl+Space",
    ] {
        assert!(
            detect_os_hotkey_conflict(safe_win, HotkeyPlatform::Windows).is_none(),
            "`{safe_win}` must be conflict-free on Windows"
        );
    }

    // 3. Linux GNOME / KDE compositor shortcuts (Wayland & X11).
    let linux = HotkeyPlatform::Linux { wayland: true };
    for linux_reserved in [
        "Super+Space",
        "Super+L",
        "Super+A",
        "Super+V",
        "Super+Tab",
        "Super+ArrowRight",
        "Alt+F1",
        "Alt+F2",
        "Alt+F4",
        "Alt+Tab",
        "Ctrl+Alt+T",
        "Ctrl+Alt+L",
        "Ctrl+Alt+Delete",
    ] {
        let hit = detect_os_hotkey_conflict(linux_reserved, linux)
            .unwrap_or_else(|| panic!("missing Linux DE conflict for `{linux_reserved}`"));
        assert_eq!(hit.kind, OsConflictKind::LinuxDesktopReserved);
    }
    for safe_linux in [
        "Alt+Space",
        "Ctrl+Space",
        "Super+Alt+Space",
        "CmdOrCtrl+Space",
    ] {
        assert!(
            detect_os_hotkey_conflict(safe_linux, linux).is_none(),
            "`{safe_linux}` must be conflict-free on Linux"
        );
    }

    // Setting a conflicting custom hotkey surfaces a conflict warning in platform guidance.
    let dir = tempfile::tempdir().expect("tempdir");
    let mut win_mgr = HotkeySetupManager::load_for_platform(dir.path(), HotkeyPlatform::Windows);
    let win_status = win_mgr.set_custom_hotkey("Win+R").expect("set Win+R");
    assert!(win_status.guidance.contains("Conflict warning"));

    let mut mac_mgr = HotkeySetupManager::load_for_platform(dir.path(), HotkeyPlatform::Macos);
    let _ = mac_mgr
        .set_custom_hotkey("Command+Space")
        .expect("set Command+Space");
    let plist = r#"{"64": {"enabled": true, "value": {"parameters": [65535, 49, 1048576]}}}"#;
    let inspected = mac_mgr.inspect_document(plist).expect("inspect plist");
    assert!(inspected.guidance.contains("Spotlight"));
}
