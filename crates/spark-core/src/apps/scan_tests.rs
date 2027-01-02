use std::ffi::OsString;
use std::path::PathBuf;

use super::AppIndex;
use super::macos::{macos_app_roots, scan_bundle_tree};
use super::xdg::{application_dirs, scan_desktop_dir};

#[test]
fn scans_xml_bundles_without_following_symlink_directories() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("Amp.app");
    std::fs::create_dir_all(app.join("Contents")).unwrap();
    std::fs::write(
        app.join("Contents").join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key>
<string>Foo &amp; Bar</string>
<key>CFBundleName</key>
<string>Ignored</string>
<key>CFBundleIdentifier</key>
<string>com.example.foo</string>
</dict></plist>"#,
    )
    .unwrap();
    std::fs::create_dir_all(root.path().join("Nested").join("Beta.app")).unwrap();
    std::fs::create_dir_all(root.path().join("Nested").join("Deep").join("Gamma.app")).unwrap();
    std::fs::create_dir_all(root.path().join(".Hidden.app")).unwrap();
    std::fs::create_dir_all(app.join("Contents").join("Inner.app")).unwrap();
    let pane = root.path().join("Sound.prefPane");
    std::fs::create_dir_all(pane.join("Contents")).unwrap();
    std::fs::write(
        pane.join("Contents").join("Info.plist"),
        "<plist><dict><key>CFBundleName</key><string>Sound</string></dict></plist>",
    )
    .unwrap();

    let mut entries = Vec::new();
    scan_bundle_tree(root.path(), 1, &mut entries);
    let amp = entries
        .iter()
        .find(|entry| entry.path.ends_with("Amp.app"))
        .unwrap();
    assert_eq!(amp.name, "Foo & Bar");
    assert_eq!(
        amp.keywords,
        vec!["com.example.foo".to_string(), "foo".to_string()]
    );
    assert!(!amp.is_setting);
    assert!(entries.iter().any(|entry| entry.path.ends_with("Beta.app")));
    assert!(
        entries
            .iter()
            .all(|entry| !entry.path.contains("Gamma.app"))
    );
    assert!(
        entries
            .iter()
            .all(|entry| !entry.path.contains("Inner.app"))
    );
    assert!(
        entries
            .iter()
            .all(|entry| !entry.path.contains(".Hidden.app"))
    );
    let sound = entries
        .iter()
        .find(|entry| entry.path.ends_with("Sound.prefPane"))
        .unwrap();
    assert!(sound.is_setting);
    assert_eq!(sound.name, "Sound");

    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(outside.path().join("Outside.app")).unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).unwrap();
        let mut linked = Vec::new();
        scan_bundle_tree(root.path(), 1, &mut linked);
        assert!(
            linked
                .iter()
                .all(|entry| !entry.path.contains("Outside.app"))
        );
    }
}

#[test]
fn parses_desktop_entries_without_leaving_the_directory() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("files.desktop"),
        "Name=Files & Stuff\nType=Application\nCategories=Utility;Settings;\nKeywords=fm;files;\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("hidden.desktop"),
        "[Desktop Entry]\nName=Hidden\nType=Application\nNoDisplay=true\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("link.desktop"),
        "[Desktop Entry]\nName=Link\nType=Link\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("headerless.desktop"),
        "Name=Headerless\n\n[Desktop Action New]\nName=Other\n",
    )
    .unwrap();
    std::fs::write(
        root.path().join("other.desktop"),
        "[Desktop Action]\nName=Nope\nType=Application\n",
    )
    .unwrap();
    std::fs::create_dir(root.path().join("nested")).unwrap();
    std::fs::write(
        root.path().join("nested").join("deep.desktop"),
        "[Desktop Entry]\nName=Deep\nType=Application\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        let elsewhere = tempfile::tempdir().unwrap();
        std::fs::write(
            elsewhere.path().join("ghost.desktop"),
            "[Desktop Entry]\nName=Ghost\nType=Application\n",
        )
        .unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), root.path().join("alias")).unwrap();
    }

    let mut entries = Vec::new();
    scan_desktop_dir(root.path(), &mut entries);
    let names: Vec<_> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert!(names.contains(&"Files & Stuff"));
    assert!(names.contains(&"Headerless"));
    assert!(!names.contains(&"Hidden"));
    assert!(!names.contains(&"Link"));
    assert!(!names.contains(&"Nope"));
    assert!(!names.contains(&"Deep"));
    assert!(!names.contains(&"Ghost"));
    let files = entries
        .iter()
        .find(|entry| entry.name == "Files & Stuff")
        .unwrap();
    assert!(files.is_setting);
    assert_eq!(files.keywords, vec!["fm".to_string(), "files".to_string()]);
}

#[test]
fn xdg_dirs_follow_the_spec_and_macos_roots_include_home() {
    let dirs = application_dirs(
        Some(OsString::from("/tmp/data")),
        Some(OsString::from("/a:/b")),
        Some(PathBuf::from("/opt/spark-test-home")),
    );
    assert_eq!(
        dirs,
        vec![
            PathBuf::from("/tmp/data/applications"),
            PathBuf::from("/a/applications"),
            PathBuf::from("/b/applications"),
        ]
    );
    let defaults = application_dirs(None, None, Some(PathBuf::from("/opt/spark-test-home")));
    assert_eq!(
        defaults,
        vec![
            PathBuf::from("/opt/spark-test-home/.local/share/applications"),
            PathBuf::from("/usr/share/applications"),
            PathBuf::from("/usr/local/share/applications"),
        ]
    );
    let roots = macos_app_roots(Some(PathBuf::from("/opt/spark-test-macos")));
    assert!(roots.iter().any(|path| path.ends_with("Applications")));
    assert!(roots.iter().any(|path| path.ends_with("Utilities")));
}

#[test]
fn scan_system_indexes_finder_on_macos() {
    let index = AppIndex::scan_system();
    #[cfg(target_os = "macos")]
    {
        assert!(
            index
                .entries()
                .iter()
                .any(|entry| { entry.path.ends_with("Finder.app") || entry.name == "Finder" }),
            "expected Finder in the system scan"
        );
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = index.entries();
    }
}
