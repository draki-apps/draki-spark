use std::path::{Path, PathBuf};
use std::time::Instant;

use super::freedesktop::{
    IconSearchDirs, build_theme_chain, default_icon_search_dirs, parse_desktop_icon,
    parse_gsettings_theme, resolve_freedesktop_icon,
};
use super::linux::{LinuxIconTarget, render_with_search_dirs};
use super::macos::resolve_app_bundle;
use super::png::{bgra_to_rgba_in_place, encode_rgba_png};
use super::windows::normalize_windows_target_path;
use super::{cache_key, cached_app_icon, icon_cache, is_png_file, resolve_action_icon_path};

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

const TINY_SVG: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="#2b8cff"/></svg>"##;

struct TempSandbox(PathBuf);

impl TempSandbox {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "draki-spark-icons-{tag}-{}-{}",
            std::process::id(),
            cache_key(&format!("{:?}", Instant::now()))
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp icon test sandbox");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempSandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn resolves_app_bundle_and_rejects_non_apps() {
    assert_eq!(
        resolve_app_bundle("/Applications/FastNet.app/Contents/MacOS/fastnet"),
        Some(PathBuf::from("/Applications/FastNet.app"))
    );
    assert_eq!(
        resolve_app_bundle("/Applications/FastNet.app"),
        Some(PathBuf::from("/Applications/FastNet.app"))
    );
    assert!(resolve_app_bundle("/tmp/notes.txt").is_none());
    assert!(cached_app_icon("").is_empty());
    assert!(cached_app_icon("/tmp/notes.txt").is_empty());
}

#[test]
fn action_icons_memoize_lock_free_and_preserve_fallbacks() {
    for key in ["copy", "copy-absolute", "filename", "folder", "", "FINDER"] {
        assert!(resolve_action_icon_path(key).is_empty());
    }
    let finder = resolve_action_icon_path("finder");
    let vscode = resolve_action_icon_path("vscode");
    let terminal = resolve_action_icon_path("terminal");
    #[cfg(target_os = "macos")]
    if Path::new("/System/Library/CoreServices/Finder.app").is_dir() {
        assert!(is_png_file(Path::new(&finder)));
    }
    for path in [&finder, &vscode, &terminal] {
        assert!(path.is_empty() || Path::new(path).is_file(), "{path}");
    }
    {
        let _held = icon_cache().write().expect("icon cache rwlock");
        assert_eq!(resolve_action_icon_path("finder"), finder);
        assert_eq!(resolve_action_icon_path("vscode"), vscode);
        assert_eq!(resolve_action_icon_path("terminal"), terminal);
    }
}

#[cfg(unix)]
#[test]
fn subprocess_runners_kill_timed_out_children_and_capture_stdout() {
    use super::{
        MAX_SUBPROCESS_STDOUT_BYTES, SUBPROCESS_TIMEOUT, run_stdout_with_timeout, run_with_timeout,
    };
    use std::process::Command;
    use std::time::Duration;
    assert!(run_with_timeout(
        &mut Command::new("true"),
        SUBPROCESS_TIMEOUT
    ));
    let mut echo = Command::new("sh");
    echo.args(["-c", "printf \"'Yaru-dark'\\n\""]);
    let out = run_stdout_with_timeout(&mut echo, SUBPROCESS_TIMEOUT).expect("stdout");
    assert_eq!(parse_gsettings_theme(&out).as_deref(), Some("Yaru-dark"));

    let mut flood = Command::new("sh");
    flood.args([
        "-c",
        "dd if=/dev/zero bs=1024 count=200 2>/dev/null | tr '\\0' 'x'",
    ]);
    let flood_start = Instant::now();
    let capped = run_stdout_with_timeout(&mut flood, Duration::from_secs(2)).expect("flood stdout");
    assert_eq!(capped.len() as u64, MAX_SUBPROCESS_STDOUT_BYTES);
    assert!(flood_start.elapsed() < Duration::from_secs(2));

    let rsvg = super::linux::rsvg_convert_args(Path::new("/tmp/o.png"), Path::new("--evil.svg"));
    assert_eq!(&rsvg[rsvg.len() - 2..], ["--", "--evil.svg"]);

    let start = Instant::now();
    let mut slow = Command::new("sleep");
    slow.arg("5");
    assert!(!run_with_timeout(&mut slow, Duration::from_millis(50)));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[cfg(target_os = "macos")]
#[test]
fn caches_png_from_bundle_icon_file() {
    let sandbox = TempSandbox::new("macos-bundle");
    let resources = sandbox.path().join("Demo.app/Contents/Resources");
    std::fs::create_dir_all(&resources).unwrap();
    std::fs::write(
        sandbox.path().join("Demo.app/Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?><plist><dict>
<key>CFBundleIconFile</key><string>AppIcon</string></dict></plist>"#,
    )
    .unwrap();
    std::fs::write(resources.join("AppIcon.png"), TINY_PNG).unwrap();
    let bundle = sandbox
        .path()
        .join("Demo.app")
        .to_string_lossy()
        .into_owned();
    let first = cached_app_icon(&bundle);
    assert!(first.ends_with(".png") && is_png_file(Path::new(&first)));
    assert_eq!(first, cached_app_icon(&bundle));
}

#[test]
fn linux_parses_gsettings_theme_and_desktop_icon_entries() {
    assert_eq!(
        parse_gsettings_theme("'Adwaita'\n").as_deref(),
        Some("Adwaita")
    );
    assert_eq!(
        parse_gsettings_theme("\"Papirus-Dark\"").as_deref(),
        Some("Papirus-Dark")
    );
    assert_eq!(parse_gsettings_theme("@as []"), None);
    assert_eq!(parse_gsettings_theme("'../escape'"), None);

    let desktop = "\
# Leading comment
[Desktop Action new-window]
Icon=wrong-action-icon

[Desktop Entry]
Type=Application
Name=GNOME Files
Icon = org.gnome.Nautilus

[Desktop Action new-tab]
Icon=wrong-tab-icon
";
    assert_eq!(
        parse_desktop_icon(desktop).as_deref(),
        Some("org.gnome.Nautilus")
    );
    let quoted = "[Desktop Entry]\nName=Custom\nIcon=\"/opt/custom/app.svg\"\n";
    assert_eq!(
        parse_desktop_icon(quoted).as_deref(),
        Some("/opt/custom/app.svg")
    );
}

#[test]
fn linux_freedesktop_theme_inheritance_and_size_precedence() {
    let sandbox = TempSandbox::new("linux-freedesktop");
    let fake_home = sandbox.path().join("acct");
    let user_icons = fake_home.join(".local/share/icons");
    let sys_icons = sandbox.path().join("usr-share-icons");
    let flatpak_icons = sandbox.path().join("flatpak-icons");
    let pixmaps = sandbox.path().join("pixmaps");

    let defaults = default_icon_search_dirs(Some(&fake_home), None);
    assert_eq!(defaults.theme_roots[0], user_icons);
    assert!(
        defaults
            .theme_roots
            .contains(&fake_home.join(".local/share/flatpak/exports/share/icons"))
    );
    assert!(
        defaults
            .theme_roots
            .contains(&PathBuf::from("/usr/share/icons"))
    );
    assert!(
        defaults
            .theme_roots
            .contains(&PathBuf::from("/var/lib/flatpak/exports/share/icons"))
    );
    assert_eq!(
        defaults.pixmap_roots[0],
        PathBuf::from("/usr/share/pixmaps")
    );

    // Theme inheritance: Yaru-blue -> Inherits=Yaru -> Adwaita -> hicolor
    std::fs::create_dir_all(sys_icons.join("Yaru-blue")).unwrap();
    std::fs::write(
        sys_icons.join("Yaru-blue/index.theme"),
        "[Icon Theme]\nName=Yaru-blue\nInherits=Yaru, Humanity\n",
    )
    .unwrap();
    let dirs = IconSearchDirs {
        theme_roots: vec![user_icons.clone(), sys_icons.clone(), flatpak_icons.clone()],
        pixmap_roots: vec![pixmaps.clone(), sys_icons.clone()],
    };
    assert_eq!(
        build_theme_chain("'Yaru-blue'", &dirs.theme_roots),
        vec!["Yaru-blue", "Yaru", "Humanity", "Adwaita", "hicolor"]
    );

    // Size precedence inside active theme: 64x64 beats 128x128, 48x48, scalable; .png beats .svg
    for rel in [
        "Yaru/128x128/apps/firefox.png",
        "Yaru/48x48/apps/firefox.png",
        "Yaru/scalable/apps/firefox.svg",
        "Adwaita/64x64/apps/firefox.png",
    ] {
        let p = sys_icons.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, TINY_PNG).unwrap();
    }
    assert_eq!(
        resolve_freedesktop_icon("firefox", "Yaru-blue", &dirs),
        Some(sys_icons.join("Yaru/128x128/apps/firefox.png"))
    );

    // Adding 64x64 in Yaru immediately outranks 128x128, and user_icons outranks sys_icons
    let sys_64 = sys_icons.join("Yaru/64x64/apps/firefox.svg");
    std::fs::create_dir_all(sys_64.parent().unwrap()).unwrap();
    std::fs::write(&sys_64, TINY_SVG).unwrap();
    assert_eq!(
        resolve_freedesktop_icon("firefox", "Yaru-blue", &dirs),
        Some(sys_64)
    );
    let user_64_png = user_icons.join("Yaru/64x64/apps/firefox.png");
    std::fs::create_dir_all(user_64_png.parent().unwrap()).unwrap();
    std::fs::write(&user_64_png, TINY_PNG).unwrap();
    assert_eq!(
        resolve_freedesktop_icon("firefox.png", "Yaru-blue", &dirs),
        Some(user_64_png)
    );

    // Flatpak hicolor fallback + pixmaps fallback
    let fp_icon = flatpak_icons.join("hicolor/scalable/apps/org.gimp.GIMP.svg");
    std::fs::create_dir_all(fp_icon.parent().unwrap()).unwrap();
    std::fs::write(&fp_icon, TINY_SVG).unwrap();
    assert_eq!(
        resolve_freedesktop_icon("org.gimp.GIMP", "Yaru-blue", &dirs),
        Some(fp_icon.clone())
    );
    let pix_icon = pixmaps.join("legacy-tool.png");
    std::fs::create_dir_all(&pixmaps).unwrap();
    std::fs::write(&pix_icon, TINY_PNG).unwrap();
    assert_eq!(
        resolve_freedesktop_icon("legacy-tool", "Adwaita", &dirs),
        Some(pix_icon)
    );

    // End-to-end .desktop -> cached PNG copy AND .svg rasterize / fallback
    let desktop_png = sandbox.path().join("firefox.desktop");
    std::fs::write(
        &desktop_png,
        "[Desktop Entry]\nName=Firefox\nIcon=firefox\n",
    )
    .unwrap();
    let cache_png = sandbox.path().join("cache/firefox.png");
    let out_png = render_with_search_dirs(
        &LinuxIconTarget::DesktopFile(desktop_png),
        "Yaru-blue",
        &dirs,
        &cache_png,
        |_, _| false,
    )
    .expect("cached png icon");
    assert_eq!(Path::new(&out_png), cache_png);
    assert!(is_png_file(&cache_png));

    let desktop_svg = sandbox.path().join("gimp.desktop");
    std::fs::write(
        &desktop_svg,
        "[Desktop Entry]\nName=GIMP\nIcon=org.gimp.GIMP\n",
    )
    .unwrap();
    let cache_svg = sandbox.path().join("cache/gimp.png");
    let direct_svg = render_with_search_dirs(
        &LinuxIconTarget::DesktopFile(desktop_svg.clone()),
        "Yaru-blue",
        &dirs,
        &cache_svg,
        |_, _| false,
    )
    .expect("svg fallback path");
    assert_eq!(Path::new(&direct_svg), fp_icon);
    assert!(!cache_svg.exists());

    let rasterized = render_with_search_dirs(
        &LinuxIconTarget::DesktopFile(desktop_svg),
        "Yaru-blue",
        &dirs,
        &cache_svg,
        |_src, dest| std::fs::write(dest, TINY_PNG).is_ok(),
    )
    .expect("rasterized png path");
    assert_eq!(Path::new(&rasterized), cache_svg);
    assert!(is_png_file(&cache_svg));
}

#[test]
fn windows_normalizes_exe_and_lnk_paths_and_encodes_rgba_png() {
    let a = normalize_windows_target_path(
        r#"  "c:/Program Files/Microsoft VS Code//Code.EXE" --unity-launch "#,
    )
    .expect("quoted exe with args");
    let b = normalize_windows_target_path(r"\\?\C:\program files\microsoft vs code\code.exe,0")
        .expect("extended prefix with icon index");
    assert_eq!(
        a.display_path,
        r"C:\Program Files\Microsoft VS Code\Code.EXE"
    );
    assert_eq!(a.cache_key, b.cache_key);
    assert_eq!(cache_key(&a.cache_key), cache_key(&b.cache_key));

    let lnk = normalize_windows_target_path(
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Firefox.LNK",
    )
    .expect("start menu lnk");
    assert_eq!(
        lnk.display_path,
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Firefox.LNK"
    );
    assert_eq!(
        lnk.cache_key,
        r"windows:c:\programdata\microsoft\windows\start menu\programs\firefox.lnk"
    );

    let unc = normalize_windows_target_path(r"\\?\UNC\fileserver\Tools\Launcher\spark.exe,-101")
        .expect("unc path");
    assert_eq!(unc.display_path, r"\\fileserver\Tools\Launcher\spark.exe");

    for invalid in [
        "",
        r"C:\Temp\notes.txt",
        r"C:\Apps\..\Windows\explorer.exe",
        r"relative\app.exe",
        "C:\\Apps\\bad|name.exe",
        "C:\\Apps\\bad\nname.lnk",
        r#""C:\Apps\app.exe",not_an_index"#,
        r#""C:\Apps\unterminated.exe"#,
    ] {
        assert!(
            normalize_windows_target_path(invalid).is_none(),
            "expected None for {invalid:?}"
        );
    }

    let mut pixels = vec![0_u8; 64 * 64 * 4];
    pixels[0..4].copy_from_slice(&[0xff, 0x80, 0x10, 0x00]);
    bgra_to_rgba_in_place(&mut pixels);
    assert_eq!(&pixels[0..4], &[0x10, 0x80, 0xff, 0xff]);

    let png = encode_rgba_png(64, 64, &pixels).expect("64x64 png");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 64);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 64);
    assert_eq!(&png[png.len() - 8..], b"IEND\xae\x42\x60\x82");
    assert!(encode_rgba_png(0, 64, &[]).is_none());
    assert!(encode_rgba_png(64, 64, &[0; 12]).is_none());

    let sandbox = TempSandbox::new("atomic-png");
    let written = sandbox.path().join("icon.png");
    assert!(super::atomic_write_bytes(&written, "win", &png));
    assert!(is_png_file(&written));
    assert_eq!(
        super::linux::resolve_target(&written.to_string_lossy()),
        Some(LinuxIconTarget::DirectIcon(written))
    );
    assert!(super::linux::resolve_target("/tmp/notes.txt").is_none());
}
