use std::path::Path;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::{
    FilePreview, PreviewPlatform, PreviewProvider, PreviewProviderMeta, PreviewRegistry,
    preview_path_page_with_registry_async,
};

#[test]
fn builtin_defaults_follow_the_platform() {
    let registry = PreviewRegistry::with_builtin_defaults();
    assert_macos_defaults(&registry);
    assert_portable_defaults(&registry, PreviewPlatform::Linux);
    assert_portable_defaults(&registry, PreviewPlatform::Windows);
    for status in registry.list_providers(PreviewPlatform::Macos) {
        for ext in &status.extensions {
            assert!(!ext.starts_with('.'), "{ext}");
            assert_eq!(ext, &ext.to_ascii_lowercase());
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn current_platform_is_macos() {
    assert_eq!(PreviewPlatform::current(), PreviewPlatform::Macos);
}

#[test]
fn third_party_plugin_respects_defaults_and_explicit_override() {
    let root = tempfile::tempdir().unwrap();
    let notes = root.path().join("notes.txt");
    std::fs::write(&notes, "hello\n").unwrap();
    let mut registry = PreviewRegistry::with_builtin_defaults();
    registry.register(Arc::new(ScriptedProvider::new(
        "plugin:notes",
        85,
        vec![
            PreviewPlatform::Macos,
            PreviewPlatform::Linux,
            PreviewPlatform::Windows,
        ],
        vec![PreviewPlatform::Linux, PreviewPlatform::Windows],
        vec!["txt".to_string()],
        Vec::new(),
        "plugin-note",
        false,
    )));

    assert_eq!(kind_on(&registry, PreviewPlatform::Macos, &notes), "code");
    assert_eq!(
        kind_on(&registry, PreviewPlatform::Linux, &notes),
        "plugin-note"
    );
    assert_eq!(
        kind_on(&registry, PreviewPlatform::Windows, &notes),
        "plugin-note"
    );

    registry.set_override("plugin:notes", Some(true));
    assert_eq!(
        kind_on(&registry, PreviewPlatform::Macos, &notes),
        "plugin-note"
    );
    registry.set_override("plugin:notes", None);
    assert_eq!(kind_on(&registry, PreviewPlatform::Macos, &notes), "code");
}

#[test]
fn filename_plugin_overrides_core_text_until_disabled_or_declined() {
    let root = tempfile::tempdir().unwrap();
    let manifest = root.path().join("Cargo.toml");
    std::fs::write(&manifest, "[package]\nname = \"demo\"\n").unwrap();
    let mut registry = PreviewRegistry::with_builtin_defaults();
    registry.register(Arc::new(ScriptedProvider::new(
        "plugin:cargo",
        90,
        all_platforms(),
        all_platforms(),
        Vec::new(),
        vec!["Cargo.toml".to_string()],
        "cargo-manifest",
        false,
    )));

    for platform in all_platforms() {
        let preview = registry.render_for_platform(&manifest, 1, platform);
        assert_eq!(preview.kind, "cargo-manifest", "{platform:?}");
    }

    registry.set_override("plugin:cargo", Some(false));
    for platform in all_platforms() {
        let preview = registry.render_for_platform(&manifest, 1, platform);
        assert_eq!(preview.kind, "code", "{platform:?}");
        assert_eq!(preview.language, "toml");
    }

    let mut declining = PreviewRegistry::with_builtin_defaults();
    declining.register(Arc::new(ScriptedProvider::new(
        "plugin:cargo-decline",
        90,
        all_platforms(),
        all_platforms(),
        Vec::new(),
        vec!["Cargo.toml".to_string()],
        "should-not-stick",
        true,
    )));
    for platform in all_platforms() {
        let preview = declining.render_for_platform(&manifest, 1, platform);
        assert_eq!(preview.kind, "code", "{platform:?}");
        assert_eq!(preview.language, "toml");
    }
}

#[test]
fn equal_priority_keeps_registration_order() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("item.tie");
    std::fs::write(&file, "x").unwrap();
    let mut registry = PreviewRegistry::new();
    registry.register(Arc::new(ScriptedProvider::new(
        "plugin:first",
        70,
        all_platforms(),
        all_platforms(),
        vec!["tie".to_string()],
        Vec::new(),
        "first",
        false,
    )));
    registry.register(Arc::new(ScriptedProvider::new(
        "plugin:second",
        70,
        all_platforms(),
        all_platforms(),
        vec!["tie".to_string()],
        Vec::new(),
        "second",
        false,
    )));
    assert_eq!(kind_on(&registry, PreviewPlatform::Linux, &file), "first");
}

#[tokio::test]
async fn cancelled_registry_preview_returns_none() {
    let registry = PreviewRegistry::with_builtin_defaults();
    let cancel = CancellationToken::new();
    cancel.cancel();
    let preview = preview_path_page_with_registry_async(
        &registry,
        std::path::PathBuf::from("missing"),
        2,
        cancel,
    )
    .await;
    assert!(preview.is_none());
}

fn assert_macos_defaults(registry: &PreviewRegistry) {
    let listed = registry.list_providers(PreviewPlatform::Macos);
    let os = status(&listed, "builtin:os-macos");
    let os_linux = status(&listed, "builtin:os-linux");
    let os_windows = status(&listed, "builtin:os-windows");
    let portable = status(&listed, "builtin:portable-docs");
    let core = status(&listed, "builtin:core");
    assert!(os.enabled && os.default_enabled);
    assert_eq!(os.priority, 80);
    assert!(os.platforms == vec![PreviewPlatform::Macos]);
    assert!(!os_linux.enabled && !os_linux.default_enabled);
    assert!(!os_windows.enabled && !os_windows.default_enabled);
    assert!(!portable.enabled && !portable.default_enabled);
    assert_eq!(portable.priority, 40);
    assert!(core.enabled && core.default_enabled);
    assert_eq!(core.priority, 10);
    assert!(core.extensions.is_empty() && core.filenames.is_empty());
}

fn assert_portable_defaults(registry: &PreviewRegistry, platform: PreviewPlatform) {
    let listed = registry.list_providers(platform);
    let os_macos = status(&listed, "builtin:os-macos");
    let os_native = match platform {
        PreviewPlatform::Linux => status(&listed, "builtin:os-linux"),
        PreviewPlatform::Windows => status(&listed, "builtin:os-windows"),
        PreviewPlatform::Macos => os_macos,
    };
    let portable = status(&listed, "builtin:portable-docs");
    assert!(!os_macos.enabled && !os_macos.default_enabled);
    assert!(!os_macos.platforms.contains(&platform));
    assert!(os_native.enabled && os_native.default_enabled);
    assert_eq!(os_native.priority, 80);
    assert_eq!(os_native.platforms, vec![platform]);
    assert!(portable.enabled && portable.default_enabled);
    assert_eq!(portable.priority, 40);
    assert!(status(&listed, "builtin:core").enabled);
}

fn status<'a>(
    listed: &'a [crate::PreviewProviderStatus],
    id: &str,
) -> &'a crate::PreviewProviderStatus {
    listed.iter().find(|item| item.id == id).expect(id)
}

fn kind_on(registry: &PreviewRegistry, platform: PreviewPlatform, path: &Path) -> String {
    registry.render_for_platform(path, 1, platform).kind
}

fn all_platforms() -> Vec<PreviewPlatform> {
    vec![
        PreviewPlatform::Macos,
        PreviewPlatform::Linux,
        PreviewPlatform::Windows,
    ]
}

struct ScriptedProvider {
    meta: PreviewProviderMeta,
    kind: String,
    decline: bool,
}

impl ScriptedProvider {
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: &str,
        priority: i32,
        supported: Vec<PreviewPlatform>,
        defaults: Vec<PreviewPlatform>,
        extensions: Vec<String>,
        filenames: Vec<String>,
        kind: &str,
        decline: bool,
    ) -> Self {
        Self {
            meta: PreviewProviderMeta {
                id: id.to_string(),
                name: id.to_string(),
                supported_platforms: supported,
                default_platforms: defaults,
                extensions,
                filenames,
                priority,
            },
            kind: kind.to_string(),
            decline,
        }
    }
}

impl PreviewProvider for ScriptedProvider {
    fn meta(&self) -> &PreviewProviderMeta {
        &self.meta
    }

    fn render(&self, path: &Path, _page: u32) -> Option<FilePreview> {
        if self.decline {
            return None;
        }
        let display_path = path.to_string_lossy().into_owned();
        let name = path
            .file_name()
            .map(|item| item.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some(FilePreview {
            path: display_path,
            name,
            kind: self.kind.clone(),
            summary: self.meta.id.clone(),
            ..FilePreview::default()
        })
    }
}
