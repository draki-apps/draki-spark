use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::windows::{
    collect_windows_apps_from_roots, windows_appx_dirs, windows_exe_dirs, windows_start_menu_dirs,
};
use super::windows_parse::{parse_appx_manifest, parse_lnk_target};
use super::xdg::{collect_xdg_apps_in_dirs, linux_application_dirs, normalize_desktop_exec};
use super::xdg_icons::{desktop_icon_value, freedesktop_icon_roots, resolve_freedesktop_icon_in};

fn build_synthetic_lnk(local_base_path: &str) -> Vec<u8> {
    let mut bytes = vec![0u8; 0x4C];
    bytes[0..4].copy_from_slice(&(0x4Cu32).to_le_bytes());
    bytes[4..20].copy_from_slice(&[
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ]);
    // HasLinkInfo (0x02)
    bytes[20..24].copy_from_slice(&0x02u32.to_le_bytes());

    let ansi_bytes = local_base_path.as_bytes();
    let info_hdr_size = 0x1Cu32;
    let info_size = info_hdr_size as usize + ansi_bytes.len() + 1;
    let mut info = vec![0u8; info_size];
    info[0..4].copy_from_slice(&(info_size as u32).to_le_bytes());
    info[4..8].copy_from_slice(&info_hdr_size.to_le_bytes());
    info[8..12].copy_from_slice(&0x01u32.to_le_bytes()); // VolumeIDAndLocalBasePath
    info[16..20].copy_from_slice(&info_hdr_size.to_le_bytes()); // LocalBasePathOffset
    info[info_hdr_size as usize..info_hdr_size as usize + ansi_bytes.len()]
        .copy_from_slice(ansi_bytes);
    bytes.extend_from_slice(&info);
    bytes
}

#[test]
fn windows_roots_cover_start_menu_exe_and_appx_locations() {
    let start = windows_start_menu_dirs(
        Some(PathBuf::from(r"C:\TestProfile\AppData\Roaming")),
        Some(PathBuf::from(r"C:\ProgramData")),
    );
    assert_eq!(start.len(), 2);
    assert!(start[0].to_string_lossy().contains("Roaming"));
    assert!(start[1].to_string_lossy().contains("ProgramData"));

    let exes = windows_exe_dirs(
        Some(PathBuf::from(r"C:\TestProfile\AppData\Local")),
        Some(PathBuf::from(r"C:\Program Files")),
        Some(PathBuf::from(r"C:\Program Files (x86)")),
    );
    assert_eq!(exes.len(), 4);
    assert!(exes[1].to_string_lossy().contains("WindowsApps"));

    let appx = windows_appx_dirs(
        Some(PathBuf::from(r"C:\Windows")),
        Some(PathBuf::from(r"C:\Program Files")),
    );
    assert_eq!(appx.len(), 2);
}

#[test]
fn windows_scanner_indexes_lnk_exe_and_appx_with_dedup() {
    let root = tempfile::tempdir().unwrap();
    let user_sm = root.path().join("user_start_menu");
    let sys_sm = root.path().join("system_start_menu");
    let local_progs = root.path().join("local_programs");
    let appx_root = root.path().join("system_apps");
    std::fs::create_dir_all(user_sm.join("Visual Studio Code")).unwrap();
    std::fs::create_dir_all(sys_sm.join("Accessories")).unwrap();
    std::fs::create_dir_all(local_progs.join("Microsoft VS Code")).unwrap();
    std::fs::create_dir_all(local_progs.join("Obsidian")).unwrap();
    std::fs::create_dir_all(appx_root.join("Microsoft.WindowsTerminal_1.0")).unwrap();
    std::fs::create_dir_all(appx_root.join("Microsoft.VCLibs.140")).unwrap();

    // Binary .lnk pointing to Code.exe; should extract "Code" target keyword and dedup Code.exe
    let code_lnk = build_synthetic_lnk(r"C:\Local\Programs\Microsoft VS Code\Code.exe");
    assert_eq!(
        parse_lnk_target(&code_lnk).as_deref(),
        Some(r"C:\Local\Programs\Microsoft VS Code\Code.exe")
    );
    std::fs::write(
        user_sm
            .join("Visual Studio Code")
            .join("Visual Studio Code.lnk"),
        &code_lnk,
    )
    .unwrap();
    // Duplicate shortcut in system Start Menu should lose to user Start Menu
    std::fs::write(sys_sm.join("Visual Studio Code.lnk"), b"").unwrap();
    // Plain placeholder .lnk and uninstaller .lnk
    std::fs::write(sys_sm.join("Accessories").join("Notepad.lnk"), b"").unwrap();
    std::fs::write(sys_sm.join("Uninstall Foo.lnk"), b"").unwrap();
    std::fs::write(sys_sm.join("desktop.ini"), b"[.ShellClassInfo]").unwrap();

    // Raw EXEs: Code.exe (already covered by .lnk), Obsidian.exe (new), unins000.exe (ignored)
    std::fs::write(local_progs.join("Microsoft VS Code").join("Code.exe"), b"").unwrap();
    std::fs::write(local_progs.join("Obsidian").join("Obsidian.exe"), b"").unwrap();
    std::fs::write(local_progs.join("Obsidian").join("unins000.exe"), b"").unwrap();

    // Appx manifests: Windows Terminal (valid) + VCLibs framework (ignored)
    std::fs::write(
        appx_root
            .join("Microsoft.WindowsTerminal_1.0")
            .join("AppxManifest.xml"),
        r#"<?xml version="1.0" encoding="utf-8"?>
<Package>
  <Identity Name="Microsoft.WindowsTerminal" Version="1.20.0.0" />
  <Properties>
    <DisplayName>ms-resource:AppNameText</DisplayName>
  </Properties>
  <Applications>
    <Application Id="App" Executable="wt.exe">
      <uap:VisualElements DisplayName="Windows Terminal" />
    </Application>
    <Application Id="HiddenServer" Executable="OpenConsole.exe" AppListEntry="none" />
  </Applications>
</Package>"#,
    )
    .unwrap();
    std::fs::write(
        appx_root
            .join("Microsoft.VCLibs.140")
            .join("AppxManifest.xml"),
        "<Package><Properties><Framework>true</Framework></Properties></Package>",
    )
    .unwrap();

    let entries =
        collect_windows_apps_from_roots(&[user_sm.clone(), sys_sm], &[local_progs], &[appx_root]);
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"Visual Studio Code"), "{names:?}");
    assert!(names.contains(&"Notepad"), "{names:?}");
    assert!(names.contains(&"Windows Terminal"), "{names:?}");
    assert!(names.contains(&"Obsidian"), "{names:?}");
    assert!(
        !names.contains(&"Code"),
        "Code.exe must dedup with VS Code .lnk: {names:?}"
    );
    assert!(!names.iter().any(|n| n.contains("Uninstall")), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("unins")), "{names:?}");
    assert!(
        !names.iter().any(|n| n.contains("OpenConsole")),
        "{names:?}"
    );

    let vscode = entries
        .iter()
        .find(|e| e.name == "Visual Studio Code")
        .unwrap();
    assert!(vscode.path.starts_with(user_sm.to_str().unwrap()));
    assert!(
        vscode
            .keywords
            .iter()
            .any(|k| k.eq_ignore_ascii_case("Code"))
    );

    let wt = entries
        .iter()
        .find(|e| e.name == "Windows Terminal")
        .unwrap();
    assert_eq!(wt.bundle_id.as_deref(), Some("Microsoft.WindowsTerminal"));
    assert!(wt.keywords.iter().any(|k| k == "wt"));

    let parsed = parse_appx_manifest(
        Path::new("/tmp/pkg"),
        r#"<Package><Identity Name="Contoso.Calc" /><Properties><DisplayName>ms-resource:Title</DisplayName></Properties><Applications><Application Id="App" Executable="calc.exe"></Application></Applications></Package>"#,
    );
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].0.name, "Calc");
}

#[test]
fn linux_gnome_scans_flatpak_and_snap_and_deduplicates_desktop_id_and_exec() {
    let dirs = linux_application_dirs(
        None,
        Some(OsString::from("/usr/share:/var/lib/snapd/desktop")),
        Some(PathBuf::from("/opt/spark-test-user")),
    );
    assert_eq!(
        dirs,
        vec![
            PathBuf::from("/opt/spark-test-user/.local/share/applications"),
            PathBuf::from("/opt/spark-test-user/.local/share/flatpak/exports/share/applications"),
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/var/lib/snapd/desktop/applications"),
            PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        ]
    );

    assert_eq!(
        normalize_desktop_exec(
            "env BAMF_DESKTOP_FILE_HINT=/var/lib/snapd/desktop/applications/code_code.desktop /snap/bin/code --new-window %F"
        )
        .as_deref(),
        Some("code\0--new-window")
    );
    assert_eq!(
        normalize_desktop_exec(
            "/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=gimp-2.10 org.gimp.GIMP @@u %U @@"
        )
        .as_deref(),
        Some("flatpak:org.gimp.GIMP:gimp-2.10")
    );
    assert_ne!(
        normalize_desktop_exec("gnome-control-center wifi"),
        normalize_desktop_exec("gnome-control-center bluetooth")
    );

    let root = tempfile::tempdir().unwrap();
    let user_dir = root.path().join("user_apps");
    let flatpak_dir = root.path().join("flatpak_apps");
    let sys_dir = root.path().join("sys_apps");
    let snap_dir = root.path().join("snap_apps");
    for d in [&user_dir, &flatpak_dir, &sys_dir, &snap_dir] {
        std::fs::create_dir_all(d).unwrap();
    }

    // User override masks bloat.desktop via Hidden=true
    std::fs::write(
        user_dir.join("bloat.desktop"),
        "[Desktop Entry]\nName=Bloat\nType=Application\nHidden=true\nExec=bloat\n",
    )
    .unwrap();
    std::fs::write(
        sys_dir.join("bloat.desktop"),
        "[Desktop Entry]\nName=Bloat\nType=Application\nExec=bloat\n",
    )
    .unwrap();

    // Desktop ID dedup: user Nautilus wins over system Nautilus
    std::fs::write(
        user_dir.join("org.gnome.Nautilus.desktop"),
        "[Desktop Entry]\nName=Files (User)\nType=Application\nExec=nautilus --new-window %U\n",
    )
    .unwrap();
    std::fs::write(
        sys_dir.join("org.gnome.Nautilus.desktop"),
        "[Desktop Entry]\nName=Files (System)\nType=Application\nExec=/usr/bin/nautilus --new-window %U\n",
    )
    .unwrap();

    // Exec dedup: different filenames launching the same htop executable
    std::fs::write(
        sys_dir.join("htop.desktop"),
        "[Desktop Entry]\nName=Htop\nType=Application\nExec=/usr/bin/htop\n",
    )
    .unwrap();
    std::fs::write(
        snap_dir.join("htop_htop.desktop"),
        "[Desktop Entry]\nName=Htop Snap\nType=Application\nExec=env BAMF_DESKTOP_FILE_HINT=/snap/htop.desktop /snap/bin/htop\n",
    )
    .unwrap();

    // Distinct GNOME Settings panels sharing gnome-control-center binary must NOT collapse
    std::fs::write(
        sys_dir.join("gnome-wifi-panel.desktop"),
        "[Desktop Entry]\nName=Wi-Fi\nType=Application\nCategories=GNOME;GTK;Settings;\nExec=gnome-control-center wifi\n",
    )
    .unwrap();
    std::fs::write(
        sys_dir.join("gnome-bluetooth-panel.desktop"),
        "[Desktop Entry]\nName=Bluetooth\nType=Application\nCategories=GNOME;GTK;Settings;\nExec=gnome-control-center bluetooth\n",
    )
    .unwrap();

    // Flatpak app
    std::fs::write(
        flatpak_dir.join("org.gimp.GIMP.desktop"),
        "[Desktop Entry]\nName=GNU Image Manipulation Program\nType=Application\nX-Flatpak=org.gimp.GIMP\nExec=/usr/bin/flatpak run org.gimp.GIMP @@u %U @@\n",
    )
    .unwrap();

    let entries = collect_xdg_apps_in_dirs(&[user_dir, flatpak_dir, sys_dir, snap_dir]);
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "Files (User)",
            "GNU Image Manipulation Program",
            "Bluetooth",
            "Wi-Fi",
            "Htop",
        ]
    );
}

#[test]
fn resolves_freedesktop_icons_across_themes_flatpak_snap_and_direct_paths() {
    let roots = freedesktop_icon_roots(None, None, Some(PathBuf::from("/opt/spark-test-user")));
    assert!(roots.contains(&PathBuf::from(
        "/opt/spark-test-user/.local/share/flatpak/exports/share/icons"
    )));
    assert!(roots.contains(&PathBuf::from("/var/lib/flatpak/exports/share/icons")));
    assert!(roots.contains(&PathBuf::from("/var/lib/snapd/desktop/icons")));
    assert!(roots.contains(&PathBuf::from("/usr/share/pixmaps")));

    let tmp = tempfile::tempdir().unwrap();
    let user_icons = tmp.path().join("user_icons");
    let sys_icons = tmp.path().join("sys_icons");
    let pixmaps = tmp.path().join("pixmaps");
    let snap_gui = tmp.path().join("snap_gui");

    let nautilus_svg = sys_icons
        .join("Adwaita")
        .join("scalable")
        .join("apps")
        .join("org.gnome.Nautilus.svg");
    let gimp_png = user_icons
        .join("hicolor")
        .join("256x256")
        .join("apps")
        .join("org.gimp.GIMP.png");
    let yaru_png = sys_icons
        .join("Yaru")
        .join("apps")
        .join("128x128")
        .join("settings-app.png");
    let vlc_pixmap = pixmaps.join("vlc.png");
    let snap_direct = snap_gui.join("firefox.png");

    for file in [
        &nautilus_svg,
        &gimp_png,
        &yaru_png,
        &vlc_pixmap,
        &snap_direct,
    ] {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, b"icon").unwrap();
    }

    let desktop_file = tmp.path().join("org.gimp.GIMP.desktop");
    std::fs::write(
        &desktop_file,
        "[Desktop Entry]\nName=GIMP\nIcon=org.gimp.GIMP\n",
    )
    .unwrap();
    assert_eq!(
        desktop_icon_value(&desktop_file).as_deref(),
        Some("org.gimp.GIMP")
    );

    let search_roots = vec![user_icons, sys_icons, pixmaps];
    assert_eq!(
        resolve_freedesktop_icon_in("org.gimp.GIMP", &search_roots).as_deref(),
        Some(gimp_png.as_path())
    );
    assert_eq!(
        resolve_freedesktop_icon_in("org.gnome.Nautilus", &search_roots).as_deref(),
        Some(nautilus_svg.as_path())
    );
    assert_eq!(
        resolve_freedesktop_icon_in("settings-app", &search_roots).as_deref(),
        Some(yaru_png.as_path())
    );
    assert_eq!(
        resolve_freedesktop_icon_in("vlc", &search_roots).as_deref(),
        Some(vlc_pixmap.as_path())
    );
    assert_eq!(
        resolve_freedesktop_icon_in(snap_direct.to_str().unwrap(), &search_roots).as_deref(),
        Some(snap_direct.as_path())
    );
    assert!(resolve_freedesktop_icon_in("nonexistent-icon", &search_roots).is_none());
}
