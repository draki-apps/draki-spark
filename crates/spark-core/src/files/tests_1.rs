#![allow(unused_imports)]
use super::*;

#[allow(unused_imports)]
use super::tests_support::*;

#[test]
fn shortens_home_without_touching_neighbors() {
    let home = dirs::home_dir().unwrap();
    let home = home.to_string_lossy().into_owned();
    assert_eq!(shorten_home_path(&home), "~");
    assert_eq!(shorten_home_path(&format!("{home}/x")), "~/x");
    assert_eq!(shorten_home_path(&format!("{home}2")), format!("{home}2"));
    assert!(!is_path_browse_query("gg"));
    assert!(is_path_browse_query("  /tmp"));
    assert!(is_path_browse_query("~/Documents"));
    assert!(!is_path_browse_query("file"));
}

#[test]
fn browse_sorts_dirs_first_hides_dotfiles_and_completes_slashes() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    std::fs::create_dir(dir.join("zeta")).unwrap();
    std::fs::write(dir.join("aardvark.txt"), b"a").unwrap();
    std::fs::write(dir.join(".hidden"), b"h").unwrap();
    std::fs::write(dir.join(".secret"), b"s").unwrap();
    std::fs::write(dir.join("Hello.txt"), b"h").unwrap();

    let listing = format!("{}/", dir.display());
    let (badge, items) = browse_path(&listing, 10);
    assert_eq!(badge.kind, TriggerKind::Files);
    assert_eq!(badge.keyword, "/");
    assert_eq!(badge.icon_key, "folder");
    assert_eq!(badge.accent_hex, "#0A84FF");
    assert_eq!(badge.label, "Files");
    assert_eq!(badge.placeholder, "Search files");
    assert_eq!(items[0].title, "zeta");
    assert_eq!(items[0].kind, ItemKind::Directory);
    let zeta = dir.join("zeta");
    let zeta_path = zeta.to_string_lossy().into_owned();
    assert_path_actions(&items[0], &zeta_path);
    assert!(!items[0].path.as_deref().unwrap().ends_with('/'));
    assert!(items[0].autocomplete.as_deref().unwrap().ends_with('/'));
    assert!(items.iter().all(|item| item.title != ".hidden"));
    assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));

    let hidden = format!("{}/.", dir.display());
    let (_, items) = browse_path(&hidden, 10);
    assert!(items.iter().any(|item| item.title == ".hidden"));
    assert!(items.iter().any(|item| item.title == ".secret"));
    assert!(items.iter().all(|item| item.title != "aardvark.txt"));

    let filtered = format!("{}/.sec", dir.display());
    let (_, items) = browse_path(&filtered, 10);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, ".secret");

    let hello = format!("{}/hel", dir.display());
    let (_, items) = browse_path(&hello, 10);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Hello.txt");

    let (badge, items) = browse_path(&listing, 0);
    assert_eq!(badge.kind, TriggerKind::Files);
    assert!(items.is_empty());

    let (badge, items) = browse_path(&listing, 1);
    assert_eq!(badge.keyword, "/");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Directory);
}

#[test]
fn browse_normalizes_dot_segments_and_keeps_the_tilde_keyword() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("sub")).unwrap();
    std::fs::write(root.path().join("top.txt"), b"t").unwrap();
    std::fs::write(root.path().join("sub").join("child.txt"), b"c").unwrap();
    let query = format!("{}/sub/../", root.path().display());
    let (_, items) = browse_path(&query, 20);
    assert!(items.iter().any(|item| item.title == "top.txt"));
    assert!(items.iter().all(|item| item.title != "child.txt"));

    let (badge, items) = browse_path("~", 1);
    assert_eq!(badge.keyword, "~");
    assert_eq!(badge.kind, TriggerKind::Files);
    if let Some(directory) = items.iter().find(|item| item.kind == ItemKind::Directory) {
        let autocomplete = directory.autocomplete.as_deref().unwrap();
        assert!(autocomplete.ends_with('/'));
        assert!(autocomplete.starts_with("~/") || autocomplete == "~/");
    }
}

#[cfg(unix)]
#[test]
fn browse_treats_symlink_directories_as_directories() {
    let root = tempfile::tempdir().unwrap();
    let real = root.path().join("real");
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, root.path().join("link")).unwrap();
    let query = format!("{}/", root.path().display());
    let (_, items) = browse_path(&query, 10);
    let link = items.iter().find(|item| item.title == "link").unwrap();
    assert_eq!(link.kind, ItemKind::Directory);
    assert!(link.autocomplete.as_deref().unwrap().ends_with('/'));
}

#[test]
fn app_bundles_and_their_executables_use_display_name() {
    let _guard = cache_test_lock();
    let root = tempfile::tempdir().unwrap();
    let bundle = root.path().join("fastnet.app");
    let macos = bundle.join("Contents").join("MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    std::fs::write(
        bundle.join("Contents").join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key><string>FastNet</string>
<key>CFBundleName</key><string>fastnet</string>
<key>CFBundleIdentifier</key><string>com.fastnet.fast</string>
</dict></plist>"#,
    )
    .unwrap();
    std::fs::write(macos.join("fastnet"), b"bin").unwrap();
    std::fs::write(root.path().join("notes.txt"), b"n").unwrap();

    let token = CancellationToken::new();
    let apps = walk_blocking(root.path(), "fastnet", 10, &token);
    assert!(!apps.is_empty());
    assert!(apps.iter().all(|item| item.kind == ItemKind::Application));
    assert!(apps.iter().all(|item| item.title == "FastNet"));
    assert!(apps.iter().all(|item| item.icon_key == "app"));
    assert!(apps.iter().all(|item| item.badge.is_none()));
    let bundle_text = bundle.to_string_lossy().into_owned();
    assert!(
        apps.iter()
            .all(|item| item.path.as_deref() == Some(bundle_text.as_str()))
    );
    assert!(
        apps.iter()
            .all(|item| item.id == format!("app:{bundle_text}"))
    );

    let notes = walk_blocking(root.path(), "notes", 10, &token);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].kind, ItemKind::File);
    assert_eq!(notes[0].icon_key, "file");
}

#[test]
fn walk_finds_files_without_following_skipped_directories() {
    let _guard = cache_test_lock();
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("notes.txt"), b"n").unwrap();
    std::fs::create_dir_all(root.path().join("node_modules").join("pkg")).unwrap();
    std::fs::write(
        root.path()
            .join("node_modules")
            .join("pkg")
            .join("leftpad.js"),
        b"x",
    )
    .unwrap();
    std::fs::write(outside.path().join("secret.txt"), b"s").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).unwrap();

    let token = CancellationToken::new();
    let notes = walk_blocking(root.path(), "notes", 10, &token);
    assert_eq!(notes.len(), 1);
    assert!(notes[0].path.as_deref().unwrap().ends_with("notes.txt"));
    assert_eq!(notes[0].kind, ItemKind::File);
    assert_path_actions(&notes[0], notes[0].path.as_deref().unwrap());

    let hidden = walk_blocking(root.path(), "leftpad", 10, &token);
    assert!(hidden.is_empty());
    let secret = walk_blocking(root.path(), "secret", 10, &token);
    assert!(secret.is_empty());

    token.cancel();
    assert!(walk_blocking(root.path(), "notes", 10, &token).is_empty());
}

#[tokio::test]
async fn cancelled_file_search_returns_empty() {
    let token = CancellationToken::new();
    token.cancel();
    let items = search_files("notes", 10, token).await;
    assert!(items.is_empty());
    let token = CancellationToken::new();
    assert!(search_files("   ", 10, token.clone()).await.is_empty());
    assert!(search_files("notes", 0, token).await.is_empty());
}

#[test]
fn preview_directory_sorts_folders_first_and_hides_dotfiles() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("src")).unwrap();
    std::fs::write(root.path().join("main.rs"), b"fn main() {}\n").unwrap();
    std::fs::write(root.path().join(".hidden"), b"secret").unwrap();

    let preview = preview_path(root.path());
    assert_eq!(preview.kind, "directory");
    assert_eq!(preview.entries.len(), 2);
    assert!(preview.entries[0].is_dir);
    assert_eq!(preview.entries[0].name, "src");
    assert!(!preview.entries[1].is_dir);
    assert_eq!(preview.entries[1].name, "main.rs");
    assert!(!preview.truncated);
}

#[test]
fn preview_code_file_detects_language_and_escapes_backticks() {
    let root = tempfile::tempdir().unwrap();
    let rs_file = root.path().join("demo.rs");
    std::fs::write(&rs_file, "/// ```\nfn answer() -> u32 { 42 }\n").unwrap();

    let preview = preview_path(&rs_file);
    assert_eq!(preview.kind, "code");
    assert_eq!(preview.language, "rust");
    assert!(preview.markdown.starts_with("````rust\n"));
    assert!(preview.markdown.contains("fn answer() -> u32 { 42 }"));
    assert!(!preview.truncated);

    let md_file = root.path().join("notes.md");
    std::fs::write(&md_file, "# Hello\n\nBody").unwrap();
    let md_preview = preview_path(&md_file);
    assert_eq!(md_preview.kind, "markdown");
    assert_eq!(md_preview.markdown, "# Hello\n\nBody");

    let bin_file = root.path().join("image.bin");
    std::fs::write(&bin_file, [0x89, 0x50, 0x4E, 0x00, 0x01]).unwrap();
    let bin_preview = preview_path(&bin_file);
    assert_eq!(bin_preview.kind, "binary");
    assert!(bin_preview.markdown.is_empty());
}

#[tokio::test]
async fn preview_handles_missing_paths_truncation_and_cancellation() {
    let root = tempfile::tempdir().unwrap();
    let missing = preview_path(&root.path().join("does-not-exist.rs"));
    assert_eq!(missing.kind, "error");

    let empty_dir = root.path().join("empty");
    std::fs::create_dir(&empty_dir).unwrap();
    let empty_preview = preview_path(&empty_dir);
    assert_eq!(empty_preview.kind, "directory");
    assert!(empty_preview.entries.is_empty());
    assert!(!empty_preview.truncated);

    let long_file = root.path().join("long.rs");
    let lines = (0..220)
        .map(|i| format!("let x_{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(&long_file, lines).unwrap();
    let long_preview = preview_path(&long_file);
    assert_eq!(long_preview.kind, "code");
    assert!(long_preview.truncated);

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(preview_path_async(long_file, cancelled).await.is_none());
}

#[test]
fn browse_path_with_pin_keeps_hidden_files_and_truncated_names() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    std::fs::create_dir(dir.join("zeta")).unwrap();
    std::fs::write(dir.join(".env"), b"secret").unwrap();
    std::fs::write(dir.join(".other"), b"x").unwrap();
    for index in 0..20 {
        std::fs::write(dir.join(format!("file-{index:02}.txt")), b"x").unwrap();
    }
    let listing = format!("{}/", dir.display());
    let env = dir.join("nested").join("..").join(".env");
    let (_, items) = browse_path_with_pin(&listing, 16, Some(&env));
    assert!(
        items.iter().any(|item| item.title == ".env"),
        "pinned hidden files stay visible without a dot prefix"
    );
    assert!(items.iter().all(|item| item.title != ".other"));

    let late = dir.join("file-19.txt");
    let (_, items) = browse_path_with_pin(&listing, 1, Some(&late));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "zeta");
    assert_eq!(items[1].title, "file-19.txt");
    assert!(equivalent_paths(
        items[1].path.as_deref().unwrap(),
        late.to_str().unwrap()
    ));
}
