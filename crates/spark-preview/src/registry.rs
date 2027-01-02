use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::builtin;
use crate::engine::{
    PreviewCacheKey, lookup_cached_preview, mix_preview_hash, preview_cache_dir_fingerprint,
    store_cached_preview, verify_preview_target,
};
use crate::model::FilePreview;
use crate::provider::{
    PreviewPlatform, PreviewProvider, PreviewProviderMeta, PreviewProviderStatus,
};

/// Registered preview providers plus per-id user overrides.
#[derive(Clone, Default)]
pub struct PreviewRegistry {
    providers: Vec<Arc<dyn PreviewProvider>>,
    overrides: HashMap<String, bool>,
}

impl PreviewRegistry {
    pub fn new() -> Self {
        Self {
            providers: Vec::new(),
            overrides: HashMap::new(),
        }
    }

    /// macOS Quick Look (80), portable documents (40, off on macOS), and core (10).
    pub fn with_builtin_defaults() -> Self {
        let mut registry = Self::new();
        for provider in builtin::providers() {
            registry.register(provider);
        }
        registry
    }

    pub fn register(&mut self, provider: Arc<dyn PreviewProvider>) {
        self.providers.push(provider);
    }

    /// `None` clears the override and restores the platform default.
    pub fn set_override(&mut self, id: impl Into<String>, enabled: Option<bool>) {
        let id = id.into();
        match enabled {
            Some(value) => {
                self.overrides.insert(id, value);
            }
            None => {
                self.overrides.remove(&id);
            }
        }
    }

    pub fn set_overrides(&mut self, overrides: HashMap<String, bool>) {
        self.overrides = overrides;
    }

    pub fn is_enabled(&self, meta: &PreviewProviderMeta, platform: PreviewPlatform) -> bool {
        if !meta.supported_platforms.contains(&platform) {
            return false;
        }
        if let Some(value) = self.overrides.get(&meta.id) {
            return *value;
        }
        meta.default_platforms.contains(&platform)
    }

    pub fn list_providers(&self, platform: PreviewPlatform) -> Vec<PreviewProviderStatus> {
        self.providers
            .iter()
            .map(|provider| {
                let meta = provider.meta();
                PreviewProviderStatus {
                    id: meta.id.clone(),
                    name: meta.name.clone(),
                    enabled: self.is_enabled(meta, platform),
                    default_enabled: meta.supported_platforms.contains(&platform)
                        && meta.default_platforms.contains(&platform),
                    priority: meta.priority,
                    platforms: meta.supported_platforms.clone(),
                    extensions: meta.extensions.clone(),
                    filenames: meta.filenames.clone(),
                }
            })
            .collect()
    }

    pub fn render(&self, path: &Path, page: u32) -> FilePreview {
        self.render_for_platform(path, page, PreviewPlatform::current())
    }

    pub fn render_for_platform(
        &self,
        path: &Path,
        page: u32,
        platform: PreviewPlatform,
    ) -> FilePreview {
        let verified = match verify_preview_target(path) {
            Ok(target) => target,
            Err(reason) => return unavailable(path, reason),
        };
        let matched = self.ordered_matches(path, platform);
        let cache_key = if verified.metadata.is_file()
            && !matched.is_empty()
            && matched
                .iter()
                .all(|provider| provider.meta().id.starts_with("builtin:"))
        {
            let config_hash = builtin_chain_hash(&matched);
            let key = PreviewCacheKey::from_metadata(
                path.to_string_lossy().into_owned(),
                verified.resolved_path,
                &verified.metadata,
                page,
                platform,
                config_hash,
            );
            if let Some(cached) = lookup_cached_preview(&key) {
                return cached;
            }
            Some(key)
        } else {
            None
        };

        for provider in matched {
            if let Some(preview) = provider.render(path, page) {
                if let Some(key) = cache_key {
                    store_cached_preview(key, &preview);
                }
                return preview;
            }
        }
        unavailable(path, "No preview provider produced a result".to_string())
    }

    fn ordered_matches(
        &self,
        path: &Path,
        platform: PreviewPlatform,
    ) -> Vec<Arc<dyn PreviewProvider>> {
        let mut matched = Vec::new();
        for provider in &self.providers {
            let meta = provider.meta();
            if self.is_enabled(meta, platform) && claims_path(meta, path) {
                matched.push(Arc::clone(provider));
            }
        }
        matched.sort_by_key(|provider| std::cmp::Reverse(provider.meta().priority));
        matched
    }
}

fn builtin_chain_hash(matched: &[Arc<dyn PreviewProvider>]) -> u64 {
    let mut hash = preview_cache_dir_fingerprint();
    for provider in matched {
        let meta = provider.meta();
        mix_preview_hash(&mut hash, meta.id.as_bytes());
        mix_preview_hash(&mut hash, &meta.priority.to_le_bytes());
    }
    hash
}

fn claims_path(meta: &PreviewProviderMeta, path: &Path) -> bool {
    if meta.filenames.is_empty() && meta.extensions.is_empty() {
        return true;
    }
    if let Some(name) = path.file_name().and_then(|item| item.to_str())
        && meta.filenames.iter().any(|candidate| candidate == name)
    {
        return true;
    }
    let Some(ext) = path.extension().and_then(|item| item.to_str()) else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    meta.extensions.iter().any(|candidate| candidate == &ext)
}

fn unavailable(path: &Path, summary: String) -> FilePreview {
    let display_path = path.to_string_lossy().into_owned();
    let name = path
        .file_name()
        .map(|item| item.to_string_lossy().into_owned())
        .filter(|item| !item.is_empty())
        .unwrap_or_else(|| display_path.clone());
    FilePreview {
        path: display_path,
        name,
        kind: "error".to_string(),
        summary,
        ..FilePreview::default()
    }
}
