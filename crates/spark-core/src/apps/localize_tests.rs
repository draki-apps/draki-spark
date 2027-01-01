use super::AppIndex;
use super::macos::load_bundle;
use super::xdg::scan_desktop_dir;

#[test]
fn chinese_localized_names_stay_aliases_and_match() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("Calculator.app");
    std::fs::create_dir_all(app.join("Contents/Resources/zh_CN.lproj")).unwrap();
    std::fs::write(
        app.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key><string>Calculator</string>
<key>CFBundleName</key><string>Calculator</string>
<key>CFBundleIdentifier</key><string>com.apple.calculator</string>
</dict></plist>"#,
    )
    .unwrap();
    let mut utf16: Vec<u8> = vec![0xFF, 0xFE];
    let body = r#"/* ignore */
"CFBundleDisplayName" = "计算器";
// "CFBundleName" = "错误";
"#;
    for unit in body.encode_utf16() {
        utf16.extend(unit.to_le_bytes());
    }
    std::fs::write(
        app.join("Contents/Resources/zh_CN.lproj/InfoPlist.strings"),
        utf16,
    )
    .unwrap();

    let pane = root.path().join("Sound.prefPane");
    std::fs::create_dir_all(pane.join("Contents/Resources")).unwrap();
    std::fs::write(
        pane.join("Contents/Info.plist"),
        "<plist><dict><key>CFBundleName</key><string>Sound</string></dict></plist>",
    )
    .unwrap();
    std::fs::write(
        pane.join("Contents/Resources/InfoPlist.loctable"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>LocProvenance</key>
<dict><key>zh_CN</key><integer>1</integer></dict>
<key>zh_CN</key>
<dict>
<key>CFBundleDisplayName</key><string>声音</string>
<key>CFBundleName</key><string>声音</string>
</dict>
</dict></plist>"#,
    )
    .unwrap();

    let calculator = load_bundle(&app).unwrap();
    assert_eq!(calculator.name, "Calculator");
    assert!(
        calculator
            .keywords
            .iter()
            .any(|keyword| keyword == "计算器")
    );
    assert!(
        calculator
            .keywords
            .iter()
            .any(|keyword| keyword == "com.apple.calculator")
    );
    let sound = load_bundle(&pane).unwrap();
    assert_eq!(sound.name, "Sound");
    assert!(sound.is_setting);
    assert!(sound.keywords.iter().any(|keyword| keyword == "声音"));

    let index = AppIndex::from_entries(vec![calculator, sound]);
    assert_eq!(index.search("计算器", 5)[0].title, "Calculator");
    assert_eq!(index.search("计算", 5)[0].title, "Calculator");
    assert_eq!(index.search("声音", 5)[0].title, "Sound");
    assert_eq!(index.search("Calculator", 5)[0].title, "Calculator");
    assert!(index.search("访达", 5).is_empty());

    let desktop = root.path().join("apps");
    std::fs::create_dir_all(&desktop).unwrap();
    std::fs::write(
        desktop.join("files.desktop"),
        "[Desktop Entry]\nName=Files\nName[zh_CN]=文件\nType=Application\nKeywords=fm;\n",
    )
    .unwrap();
    let mut entries = Vec::new();
    scan_desktop_dir(&desktop, &mut entries);
    assert_eq!(entries[0].name, "Files");
    assert_eq!(
        entries[0].keywords,
        vec!["fm".to_string(), "文件".to_string()]
    );
    let files = AppIndex::from_entries(entries);
    assert_eq!(files.search("文件", 3)[0].title, "Files");
}
