use std::path::Path;
use std::sync::{Arc, OnceLock};

use crate::engine::{
    os_linux_extensions, os_macos_extensions, os_windows_extensions, portable_extensions,
    render_core, render_os_linux, render_os_macos, render_os_windows, render_portable,
};
use crate::model::FilePreview;
use crate::provider::{PreviewPlatform, PreviewProvider, PreviewProviderMeta};

enum BuiltinRoute {
    OsMacos,
    OsLinux,
    OsWindows,
    Portable,
    Core,
}

struct BuiltinProvider {
    meta: PreviewProviderMeta,
    route: BuiltinRoute,
}

impl PreviewProvider for BuiltinProvider {
    fn meta(&self) -> &PreviewProviderMeta {
        &self.meta
    }

    fn render(&self, path: &Path, page: u32) -> Option<FilePreview> {
        match self.route {
            BuiltinRoute::OsMacos => render_os_macos(path, page),
            BuiltinRoute::OsLinux => render_os_linux(path, page),
            BuiltinRoute::OsWindows => render_os_windows(path, page),
            BuiltinRoute::Portable => render_portable(path, page),
            BuiltinRoute::Core => render_core(path, page),
        }
    }
}

pub(crate) fn providers() -> Vec<Arc<dyn PreviewProvider>> {
    static BUILTINS: OnceLock<Vec<Arc<dyn PreviewProvider>>> = OnceLock::new();
    BUILTINS
        .get_or_init(|| {
            vec![
                Arc::new(builtin(
                    "builtin:os-macos",
                    "macOS Quick Look",
                    vec![PreviewPlatform::Macos],
                    vec![PreviewPlatform::Macos],
                    os_macos_extensions(),
                    80,
                    BuiltinRoute::OsMacos,
                )),
                Arc::new(builtin(
                    "builtin:os-linux",
                    "Linux GNOME Thumbnails",
                    vec![PreviewPlatform::Linux],
                    vec![PreviewPlatform::Linux],
                    os_linux_extensions(),
                    80,
                    BuiltinRoute::OsLinux,
                )),
                Arc::new(builtin(
                    "builtin:os-windows",
                    "Windows Shell Thumbnails",
                    vec![PreviewPlatform::Windows],
                    vec![PreviewPlatform::Windows],
                    os_windows_extensions(),
                    80,
                    BuiltinRoute::OsWindows,
                )),
                Arc::new(builtin(
                    "builtin:portable-docs",
                    "Portable documents",
                    all_platforms(),
                    vec![PreviewPlatform::Linux, PreviewPlatform::Windows],
                    portable_extensions(),
                    40,
                    BuiltinRoute::Portable,
                )),
                Arc::new(builtin(
                    "builtin:core",
                    "Core preview",
                    all_platforms(),
                    all_platforms(),
                    &[],
                    10,
                    BuiltinRoute::Core,
                )),
            ]
        })
        .clone()
}

fn builtin(
    id: &str,
    name: &str,
    supported: Vec<PreviewPlatform>,
    defaults: Vec<PreviewPlatform>,
    extensions: &[&str],
    priority: i32,
    route: BuiltinRoute,
) -> BuiltinProvider {
    BuiltinProvider {
        meta: PreviewProviderMeta {
            id: id.to_string(),
            name: name.to_string(),
            supported_platforms: supported,
            default_platforms: defaults,
            extensions: extensions.iter().map(|ext| (*ext).to_string()).collect(),
            filenames: Vec::new(),
            priority,
        },
        route,
    }
}

fn all_platforms() -> Vec<PreviewPlatform> {
    vec![
        PreviewPlatform::Macos,
        PreviewPlatform::Linux,
        PreviewPlatform::Windows,
    ]
}
