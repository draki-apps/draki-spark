//! Rich file previews with a per-platform provider registry.
//!
//! [`FilePreview`] is owned by this crate so `spark-core` can depend on `spark-preview`
//! and re-export the type without a cycle.

mod builtin;
mod engine;
mod model;
mod provider;
mod registry;

pub use model::{FilePreview, PreviewDirEntry};
pub use provider::{PreviewPlatform, PreviewProvider, PreviewProviderMeta, PreviewProviderStatus};
pub use registry::PreviewRegistry;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokio_util::sync::CancellationToken;

fn builtin_default_registry() -> &'static PreviewRegistry {
    static DEFAULT_REGISTRY: OnceLock<PreviewRegistry> = OnceLock::new();
    DEFAULT_REGISTRY.get_or_init(PreviewRegistry::with_builtin_defaults)
}

/// Computes a bounded preview for `path` using the built-in provider defaults.
///
/// PDF previews use page 1. See [`preview_path_page`].
pub fn preview_path(path: &Path) -> FilePreview {
    preview_path_page(path, 1)
}

/// Like [`preview_path`], selecting a 1-based PDF page.
///
/// Non-PDF files ignore `page`. Values outside `1..=page_count` are clamped by the renderer.
pub fn preview_path_page(path: &Path, page: u32) -> FilePreview {
    builtin_default_registry().render(path, page)
}

/// [`preview_path`] against an explicit registry.
pub fn preview_path_with_registry(registry: &PreviewRegistry, path: &Path) -> FilePreview {
    registry.render(path, 1)
}

/// [`preview_path_page`] against an explicit registry.
pub fn preview_path_page_with_registry(
    registry: &PreviewRegistry,
    path: &Path,
    page: u32,
) -> FilePreview {
    registry.render(path, page)
}

/// Async cancellable wrapper around [`preview_path`] that keeps file I/O off the UI thread.
pub async fn preview_path_async(path: PathBuf, cancel: CancellationToken) -> Option<FilePreview> {
    preview_path_page_async(path, 1, cancel).await
}

/// Async cancellable wrapper around [`preview_path_page`].
///
/// Cancellation is checked before the blocking read starts. An in-flight preview on the
/// blocking pool is not aborted, but a cancelled token returns `None` instead of waiting.
pub async fn preview_path_page_async(
    path: PathBuf,
    page: u32,
    cancel: CancellationToken,
) -> Option<FilePreview> {
    preview_path_page_with_registry_async(builtin_default_registry(), path, page, cancel).await
}

/// Async [`preview_path`] against an explicit registry.
pub async fn preview_path_with_registry_async(
    registry: &PreviewRegistry,
    path: PathBuf,
    cancel: CancellationToken,
) -> Option<FilePreview> {
    preview_path_page_with_registry_async(registry, path, 1, cancel).await
}

/// Async [`preview_path_page`] against an explicit registry.
pub async fn preview_path_page_with_registry_async(
    registry: &PreviewRegistry,
    path: PathBuf,
    page: u32,
    cancel: CancellationToken,
) -> Option<FilePreview> {
    if cancel.is_cancelled() {
        return None;
    }
    let registry = registry.clone();
    let task = tokio::task::spawn_blocking(move || registry.render(&path, page));
    tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        joined = task => joined.ok(),
    }
}

#[cfg(test)]
mod registry_tests;
