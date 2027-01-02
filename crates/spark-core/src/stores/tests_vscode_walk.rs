use super::*;

#[test]
fn discovers_editor_snippet_roots_and_nested_files() {
    let home = Path::new("/mac-fixture/ada");
    let macos = platform_snippet_roots(&RootEnv {
        os: HostOs::Macos,
        home: Some(home),
        xdg_config_home: Some("/mac-fixture/ada/.config"),
        local_app_data: None,
        roaming_app_data: None,
    });
    assert!(
        macos
            .iter()
            .any(|root| { root.id == "nvim" && root.path == home.join(".config/nvim/snippets") })
    );
    assert!(
        macos.iter().any(|root| {
            root.path == home.join("Library/Application Support/Code/User/snippets")
        })
    );
    assert!(macos.iter().any(|root| {
        root.path == home.join("Library/Application Support/Cursor/User/snippets")
    }));
    assert!(macos.iter().any(|root| {
        root.path == home.join("Library/Application Support/Windsurf/User/snippets")
    }));
    assert!(macos.iter().any(|root| root.id == "nvim-xdg"));

    let linux_home = Path::new("/linux-fixture/ada");
    let linux = platform_snippet_roots(&RootEnv {
        os: HostOs::Linux,
        home: Some(linux_home),
        xdg_config_home: None,
        local_app_data: None,
        roaming_app_data: None,
    });
    assert!(
        linux
            .iter()
            .any(|root| root.path == linux_home.join(".config/Code/User/snippets"))
    );
    assert!(
        linux
            .iter()
            .any(|root| root.path == linux_home.join(".config/nvim/snippets"))
    );

    let local = Path::new("/local");
    let roaming = Path::new("/roaming");
    let windows = platform_snippet_roots(&RootEnv {
        os: HostOs::Windows,
        home: Some(Path::new("/win-fixture")),
        xdg_config_home: None,
        local_app_data: Some(local),
        roaming_app_data: Some(roaming),
    });
    assert!(
        windows
            .iter()
            .any(|root| root.id == "nvim" && root.path == local.join("nvim/snippets"))
    );
    assert!(
        windows
            .iter()
            .any(|root| root.id == "vscode" && root.path == roaming.join("Code/User/snippets"))
    );
    assert!(
        windows
            .iter()
            .any(|root| root.path == roaming.join("Cursor/User/snippets"))
    );
    assert!(
        windows
            .iter()
            .any(|root| root.path == roaming.join("Windsurf/User/snippets"))
    );

    let dir = tempfile::tempdir().unwrap();
    let nvim = dir.path().join("nvim");
    std::fs::create_dir_all(nvim.join("lang").join("too").join("far")).unwrap();
    std::fs::write(nvim.join("package.json"), "{}").unwrap();
    std::fs::write(nvim.join(".secret.json"), r#"{}"#).unwrap();
    std::fs::write(nvim.join("lang").join("rust.json"), "{}").unwrap();
    std::fs::write(nvim.join("lang").join("too").join("seen.json"), "{}").unwrap();
    std::fs::write(
        nvim.join("lang")
            .join("too")
            .join("far")
            .join("hidden-by-depth.json"),
        "{}",
    )
    .unwrap();
    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let sources = discover_from_roots(vec![
        snippet_root("nvim", "Neovim", nvim.clone()),
        snippet_root("vscode", "VS Code", empty),
        snippet_root("nvim-xdg", "Neovim (XDG)", nvim),
    ]);
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id, "nvim");
    assert_eq!(sources[0].label, "Neovim");
    assert_eq!(sources[0].file_count, 2);
}
