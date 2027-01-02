use std::path::Path;

use super::bplist::BplistView;
use super::index::{AppEntry, AppIndex};
use super::macos::{MacosSeen, load_bundle, scan_bundle_tree_dedup};
use super::windows::{MAX_APP_METADATA_BYTES, read_capped_bytes, read_capped_utf8};
use super::windows_parse::{
    is_safe_appx_executable, parse_appx_manifest, parse_lnk_target, xml_attr_in_tag,
};
use super::xdg::{collect_xdg_apps_in_dirs, normalize_desktop_exec};
use super::xdg_icons::resolve_freedesktop_icon_in;

fn encode_test_bplist(objects: &[Vec<u8>], top: usize) -> Vec<u8> {
    let mut out = b"bplist00".to_vec();
    let mut offsets = Vec::with_capacity(objects.len());
    for obj in objects {
        offsets.push(out.len() as u16);
        out.extend_from_slice(obj);
    }
    let table_offset = out.len() as u64;
    for off in offsets {
        out.extend_from_slice(&off.to_be_bytes());
    }
    let mut trailer = [0_u8; 32];
    trailer[6] = 2; // 2-byte offsets
    trailer[7] = 1; // 1-byte object refs
    trailer[8..16].copy_from_slice(&(objects.len() as u64).to_be_bytes());
    trailer[16..24].copy_from_slice(&(top as u64).to_be_bytes());
    trailer[24..32].copy_from_slice(&table_offset.to_be_bytes());
    out.extend_from_slice(&trailer);
    out
}

fn bplist_ascii(s: &str) -> Vec<u8> {
    assert!(s.len() < 15);
    let mut v = vec![0x50 | (s.len() as u8)];
    v.extend_from_slice(s.as_bytes());
    v
}

fn bplist_ascii_long(s: &str) -> Vec<u8> {
    let mut v = vec![0x5F, 0x10, s.len() as u8];
    v.extend_from_slice(s.as_bytes());
    v
}

fn bplist_utf16(s: &str) -> Vec<u8> {
    let units: Vec<u16> = s.encode_utf16().collect();
    assert!(units.len() < 15);
    let mut v = vec![0x60 | (units.len() as u8)];
    for u in units {
        v.extend_from_slice(&u.to_be_bytes());
    }
    v
}

#[test]
fn bplist00_parser_decodes_bundle_and_loctable_without_plutil_and_rejects_corrupt_bytes() {
    // Top dict { "CFBundleDisplayName": "Spark", "CFBundleIdentifier": "dev.draki.spark" }
    let plist_bytes = encode_test_bplist(
        &[
            vec![0xD2, 1, 3, 2, 4],
            bplist_ascii_long("CFBundleDisplayName"),
            bplist_ascii("Spark"),
            bplist_ascii_long("CFBundleIdentifier"),
            bplist_ascii_long("dev.draki.spark"),
        ],
        0,
    );
    let view = BplistView::parse(&plist_bytes).expect("valid bplist00");
    assert_eq!(
        view.top_string("CFBundleDisplayName").as_deref(),
        Some("Spark")
    );
    assert_eq!(
        view.top_string("CFBundleIdentifier").as_deref(),
        Some("dev.draki.spark")
    );
    assert_eq!(view.top_string("Missing"), None);

    // Loctable { "zh_CN": { "CFBundleDisplayName": "计算器" } }
    let loctable_bytes = encode_test_bplist(
        &[
            vec![0xD1, 1, 2],
            bplist_ascii("zh_CN"),
            vec![0xD1, 3, 4],
            bplist_ascii_long("CFBundleDisplayName"),
            bplist_utf16("计算器"),
        ],
        0,
    );
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("Spark.app");
    std::fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    std::fs::write(app.join("Contents/Info.plist"), &plist_bytes).unwrap();
    std::fs::write(
        app.join("Contents/Resources/InfoPlist.loctable"),
        &loctable_bytes,
    )
    .unwrap();
    let loaded = load_bundle(&app).expect("loaded binary plist bundle");
    assert_eq!(loaded.name, "Spark");
    assert_eq!(loaded.bundle_id.as_deref(), Some("dev.draki.spark"));
    assert!(loaded.keywords.iter().any(|k| k == "计算器"));

    // Corrupt / truncated binary plist inputs never panic.
    for cut in 0..plist_bytes.len() {
        let _ = BplistView::parse(&plist_bytes[..cut]);
    }
    let mut cyclic = vec![0xD1, 0, 0];
    cyclic = encode_test_bplist(&[cyclic], 0);
    assert!(
        BplistView::parse(&cyclic)
            .unwrap()
            .top_string("loop")
            .is_none()
    );
}

#[test]
fn macos_dedup_prevents_rescanning_overlapping_roots_and_symlinked_bundles() {
    let tmp = tempfile::tempdir().unwrap();
    let sys_apps = tmp.path().join("SystemApps");
    let utils = sys_apps.join("Utilities");
    let user_apps = tmp.path().join("UserApps");
    std::fs::create_dir_all(utils.join("Terminal.app/Contents")).unwrap();
    std::fs::create_dir_all(sys_apps.join("Chess.app/Contents")).unwrap();
    std::fs::create_dir_all(&user_apps).unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(sys_apps.join("Chess.app"), user_apps.join("Chess.app"))
            .unwrap();
        std::os::unix::fs::symlink(
            tmp.path().join("NonExistent.app"),
            user_apps.join("Broken.app"),
        )
        .unwrap();
    }

    let mut seen = MacosSeen::default();
    let mut entries = Vec::new();
    scan_bundle_tree_dedup(&sys_apps, 1, &mut seen, &mut entries);
    // Overlapping Utilities root + symlinked user bundle must not emit duplicates.
    scan_bundle_tree_dedup(&utils, 1, &mut seen, &mut entries);
    scan_bundle_tree_dedup(&user_apps, 1, &mut seen, &mut entries);

    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["Chess", "Terminal"]);
}

#[test]
fn lnk_common_path_suffix_and_malformed_frames_and_top_k_dedup_stay_deterministic() {
    // Build .lnk with LocalBasePath = `C:\Apps\` and CommonPathSuffix = `Tool.exe`.
    let mut bytes = vec![0_u8; 0x4C];
    bytes[0..4].copy_from_slice(&(0x4C_u32).to_le_bytes());
    bytes[4..20].copy_from_slice(&[
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ]);
    bytes[20..24].copy_from_slice(&0x02_u32.to_le_bytes());
    let base = b"C:\\Apps\\\0";
    let suffix = b"Tool.exe\0";
    let hdr_size = 0x1C_usize;
    let info_size = hdr_size + base.len() + suffix.len();
    let mut info = vec![0_u8; info_size];
    info[0..4].copy_from_slice(&(info_size as u32).to_le_bytes());
    info[4..8].copy_from_slice(&(hdr_size as u32).to_le_bytes());
    info[8..12].copy_from_slice(&0x01_u32.to_le_bytes());
    info[16..20].copy_from_slice(&(hdr_size as u32).to_le_bytes());
    info[24..28].copy_from_slice(&((hdr_size + base.len()) as u32).to_le_bytes());
    info[hdr_size..hdr_size + base.len()].copy_from_slice(base);
    info[hdr_size + base.len()..].copy_from_slice(suffix);
    bytes.extend_from_slice(&info);
    assert_eq!(
        parse_lnk_target(&bytes).as_deref(),
        Some(r"C:\Apps\Tool.exe")
    );
    for cut in 0..bytes.len() {
        let _ = parse_lnk_target(&bytes[..cut]);
    }

    let index = AppIndex::from_entries(vec![
        AppEntry {
            name: "Alpha".into(),
            path: r"C:\Program Files\Alpha\Alpha.exe".into(),
            bundle_id: None,
            is_setting: false,
            keywords: vec![],
        },
        AppEntry {
            name: "Alpha Dup".into(),
            path: "c:/program files/alpha/alpha.exe/".into(),
            bundle_id: None,
            is_setting: false,
            keywords: vec![],
        },
        AppEntry {
            name: "Alpha Two".into(),
            path: "/Applications/Alpha2.app/".into(),
            bundle_id: None,
            is_setting: false,
            keywords: vec![],
        },
        AppEntry {
            name: "Alpha Two Dup".into(),
            path: "/Applications/Alpha2.app".into(),
            bundle_id: None,
            is_setting: false,
            keywords: vec![],
        },
    ]);
    assert_eq!(index.entries().len(), 2);
    assert!(
        index
            .item_by_id(r"app:C:\Program Files\Alpha\Alpha.exe", 42)
            .is_some()
    );
    assert_eq!(index.search("alpha", 1).len(), 1);
}

#[test]
fn windows_app_readers_cap_lnk_and_manifest_files_to_one_mib() {
    let tmp = tempfile::tempdir().unwrap();
    let huge_lnk = tmp.path().join("huge.lnk");
    let oversized = vec![b'A'; (MAX_APP_METADATA_BYTES as usize) + 65_536];
    std::fs::write(&huge_lnk, &oversized).unwrap();

    let capped = read_capped_bytes(&huge_lnk).expect("capped bytes");
    assert_eq!(capped.len() as u64, MAX_APP_METADATA_BYTES);

    let huge_xml = tmp.path().join("AppxManifest.xml");
    std::fs::write(&huge_xml, &oversized).unwrap();
    let capped_xml = read_capped_utf8(&huge_xml).expect("capped utf8");
    assert_eq!(capped_xml.len() as u64, MAX_APP_METADATA_BYTES);
}

#[test]
fn flatpak_dedup_keys_preserve_sub_application_flags_like_libreoffice() {
    let writer = normalize_desktop_exec(
        "/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=libreoffice --file-forwarding org.libreoffice.LibreOffice --writer @@u %U @@",
    )
    .unwrap();
    let calc = normalize_desktop_exec(
        "/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=libreoffice --file-forwarding org.libreoffice.LibreOffice --calc @@u %U @@",
    )
    .unwrap();
    let impress = normalize_desktop_exec(
        "/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=libreoffice --file-forwarding org.libreoffice.LibreOffice --impress @@u %U @@",
    )
    .unwrap();
    let base = normalize_desktop_exec(
        "/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=libreoffice --file-forwarding org.libreoffice.LibreOffice @@u %U @@",
    )
    .unwrap();

    assert_eq!(base, "flatpak:org.libreoffice.LibreOffice:libreoffice");
    assert_eq!(
        writer,
        "flatpak:org.libreoffice.LibreOffice:libreoffice\0--writer"
    );
    assert_eq!(
        calc,
        "flatpak:org.libreoffice.LibreOffice:libreoffice\0--calc"
    );
    assert_eq!(
        impress,
        "flatpak:org.libreoffice.LibreOffice:libreoffice\0--impress"
    );

    let dir = tempfile::tempdir().unwrap();
    for (file, title, flag) in [
        (
            "org.libreoffice.LibreOffice.writer.desktop",
            "LibreOffice Writer",
            "--writer",
        ),
        (
            "org.libreoffice.LibreOffice.calc.desktop",
            "LibreOffice Calc",
            "--calc",
        ),
        (
            "org.libreoffice.LibreOffice.impress.desktop",
            "LibreOffice Impress",
            "--impress",
        ),
    ] {
        std::fs::write(
            dir.path().join(file),
            format!(
                "[Desktop Entry]\nName={title}\nType=Application\nExec=/usr/bin/flatpak run --branch=stable --command=libreoffice org.libreoffice.LibreOffice {flag} @@u %U @@\n"
            ),
        )
        .unwrap();
    }
    let entries = collect_xdg_apps_in_dirs(&[dir.path().to_path_buf()]);
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "LibreOffice Calc",
            "LibreOffice Impress",
            "LibreOffice Writer"
        ]
    );
}

#[test]
fn xdg_icons_reject_traversal_and_separators_in_theme_names() {
    let tmp = tempfile::tempdir().unwrap();
    let icons = tmp.path().join("icons");
    let secret = tmp.path().join("outside.png");
    std::fs::create_dir_all(icons.join("hicolor/256x256/apps")).unwrap();
    std::fs::write(&secret, b"png").unwrap();
    std::fs::write(icons.join("hicolor/256x256/apps/safe-app.png"), b"png").unwrap();

    let roots = vec![icons];
    for bad in [
        "..",
        ".",
        "../outside",
        "../../../../outside",
        "sub/safe-app",
        r"sub\safe-app",
        r"..\outside",
    ] {
        assert!(
            resolve_freedesktop_icon_in(bad, &roots).is_none(),
            "must reject {bad:?}"
        );
    }
    assert!(resolve_freedesktop_icon_in("safe-app", &roots).is_some());
}

#[test]
fn appx_manifest_rejects_unsafe_executables_and_substring_attribute_collisions() {
    assert!(is_safe_appx_executable("wt.exe"));
    assert!(is_safe_appx_executable(r"app\Spark.exe"));
    for unsafe_exe in [
        "",
        "..",
        r"..\outside.exe",
        r"sub\..\outside.exe",
        "../outside.exe",
        r"C:\Windows\System32\cmd.exe",
        "C:cmd.exe",
        r"\Windows\System32\cmd.exe",
        "/usr/bin/sh",
        r"\\server\share\evil.exe",
    ] {
        assert!(
            !is_safe_appx_executable(unsafe_exe),
            "must reject {unsafe_exe:?}"
        );
    }

    assert_eq!(
        xml_attr_in_tag("DisplayName=\"NoLeadingSpace\"", "DisplayName"),
        None
    );
    assert_eq!(
        xml_attr_in_tag(
            "<uap:VisualElements ShortDisplayName=\"Short\" DisplayName=\"Full Terminal\" />",
            "DisplayName"
        )
        .as_deref(),
        Some("Full Terminal")
    );

    let xml = r#"
<Package>
  <Identity ShortName="WrongId" Name="Draki.Spark" />
  <Applications>
    <Application Id="Escape" Executable="..\evil.exe">
      <uap:VisualElements DisplayName="Evil Traversal" />
    </Application>
    <Application Id="Abs" Executable="C:\Windows\System32\cmd.exe">
      <uap:VisualElements DisplayName="Evil Absolute" />
    </Application>
    <Application Id="Valid" CustomExecutable="ignored.exe" Executable="bin\spark.exe">
      <uap:VisualElements ShortDisplayName="Mini" DisplayName="Spark Launcher" />
    </Application>
  </Applications>
</Package>"#;
    let parsed = parse_appx_manifest(Path::new("/opt/pkg"), xml);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].0.name, "Spark Launcher");
    assert_eq!(parsed[0].0.bundle_id.as_deref(), Some("Draki.Spark"));
    assert_eq!(parsed[0].1.as_deref(), Some("spark"));
}
