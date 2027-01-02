use std::path::Path;

use super::windows::{MAX_APP_METADATA_BYTES, read_capped_bytes, read_capped_utf8};
use super::windows_parse::{is_safe_appx_executable, parse_appx_manifest, xml_attr_in_tag};
use super::xdg::{collect_xdg_apps_in_dirs, normalize_desktop_exec};
use super::xdg_icons::resolve_freedesktop_icon_in;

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
