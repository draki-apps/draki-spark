use std::path::Path;

use crate::model::FilePreview;

/// Operating system that selects default preview providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewPlatform {
    Macos,
    Linux,
    Windows,
}

impl PreviewPlatform {
    /// Host platform. Unrecognized Unix targets are treated as Linux.
    pub const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::Macos
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self::Linux
        }
    }
}

/// Static description of a preview provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewProviderMeta {
    pub id: String,
    pub name: String,
    /// Platforms the provider is allowed to run on. An override cannot bypass this.
    pub supported_platforms: Vec<PreviewPlatform>,
    /// Platforms where the provider is on when the user has not set an override.
    pub default_platforms: Vec<PreviewPlatform>,
    /// Lowercase extensions without a leading dot. Empty with [`Self::filenames`] empty matches any path.
    pub extensions: Vec<String>,
    /// Exact file-name matches, such as `Cargo.toml`.
    pub filenames: Vec<String>,
    /// Higher values run first. Equal priorities keep registration order.
    pub priority: i32,
}

/// Renders a [`FilePreview`] for a path it claims.
pub trait PreviewProvider: Send + Sync {
    fn meta(&self) -> &PreviewProviderMeta;

    fn render(&self, path: &Path, page: u32) -> Option<FilePreview>;
}

/// One row from [`crate::PreviewRegistry::list_providers`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewProviderStatus {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub default_enabled: bool,
    pub priority: i32,
    pub platforms: Vec<PreviewPlatform>,
    pub extensions: Vec<String>,
    pub filenames: Vec<String>,
}
