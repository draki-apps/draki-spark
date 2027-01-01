use std::sync::Arc;

use spark_cap_media::ocr::{OcrProvider, OcrProviderMeta, OcrRegistry};
use spark_plugin_sdk::util::HostOs;
use spark_preview::{PreviewPlatform, PreviewProvider, PreviewProviderMeta, PreviewRegistry};

use super::delegate::{WasmOcrProvider, WasmPreviewProvider};
use super::setup::lock;
use super::{HostInner, PluginEntry, WasmPluginHost};

impl WasmPluginHost {
    pub fn preview_providers(&self) -> Vec<Arc<dyn PreviewProvider>> {
        self.inner.preview_providers()
    }

    pub fn build_preview_registry(&self) -> PreviewRegistry {
        (*self.preview_registry()).clone()
    }

    pub fn preview_registry(&self) -> Arc<PreviewRegistry> {
        self.inner.preview_registry()
    }

    pub fn build_ocr_registry(&self) -> OcrRegistry {
        let _cached = self.ocr_registry();
        self.inner.assemble_ocr()
    }

    pub fn ocr_registry(&self) -> Arc<OcrRegistry> {
        self.inner.ocr_registry()
    }
}

impl HostInner {
    pub(super) fn preview_registry(self: &Arc<Self>) -> Arc<PreviewRegistry> {
        if let Some(cached) = lock(&self.preview_cache).clone() {
            return cached;
        }
        let built = Arc::new(self.assemble_preview());
        let mut slot = lock(&self.preview_cache);
        if let Some(cached) = slot.clone() {
            return cached;
        }
        *slot = Some(Arc::clone(&built));
        built
    }

    pub(super) fn ocr_registry(self: &Arc<Self>) -> Arc<OcrRegistry> {
        if let Some(cached) = lock(&self.ocr_cache).clone() {
            return cached;
        }
        let built = Arc::new(self.assemble_ocr());
        let mut slot = lock(&self.ocr_cache);
        if let Some(cached) = slot.clone() {
            return cached;
        }
        *slot = Some(Arc::clone(&built));
        built
    }

    pub(super) fn invalidate_registries(&self) {
        *lock(&self.triggers_cache) = None;
        *lock(&self.preview_cache) = None;
        *lock(&self.ocr_cache) = None;
    }

    pub(super) fn preview_providers(self: &Arc<Self>) -> Vec<Arc<dyn PreviewProvider>> {
        lock(&self.plugins)
            .iter()
            .filter_map(|entry| preview_provider(Arc::clone(self), entry))
            .collect()
    }

    fn assemble_preview(self: &Arc<Self>) -> PreviewRegistry {
        let mut registry = PreviewRegistry::with_builtin_defaults();
        for provider in self.preview_providers() {
            registry.register(provider);
        }
        registry.set_overrides(lock(&self.user_overrides).clone());
        registry
    }

    pub(super) fn assemble_ocr(self: &Arc<Self>) -> OcrRegistry {
        let mut registry = OcrRegistry::with_builtins();
        for provider in self.ocr_providers() {
            registry.register(provider);
        }
        registry.set_user_overrides(lock(&self.user_overrides).clone());
        registry
    }

    fn ocr_providers(self: &Arc<Self>) -> Vec<Arc<dyn OcrProvider>> {
        lock(&self.plugins)
            .iter()
            .filter_map(|entry| ocr_provider(Arc::clone(self), entry))
            .collect()
    }

    pub(super) fn find_entry(&self, plugin_id: &str) -> Option<Arc<PluginEntry>> {
        lock(&self.plugins)
            .iter()
            .find(|entry| entry.record.manifest.id.eq_ignore_ascii_case(plugin_id))
            .cloned()
    }
}

fn preview_provider(host: Arc<HostInner>, entry: &PluginEntry) -> Option<Arc<dyn PreviewProvider>> {
    let manifest = entry.record.manifest.provides.preview.as_ref()?;
    let (supported, defaults) = preview_platforms(&manifest.platforms);
    let meta = PreviewProviderMeta {
        id: override_key(&entry.record.manifest.id),
        name: entry.record.manifest.name.clone(),
        supported_platforms: supported,
        default_platforms: defaults,
        extensions: clean_exts(&manifest.extensions),
        filenames: manifest.filenames.clone(),
        priority: manifest.priority,
    };
    Some(Arc::new(WasmPreviewProvider {
        host,
        plugin_id: entry.record.manifest.id.clone(),
        meta,
    }))
}

fn ocr_provider(host: Arc<HostInner>, entry: &PluginEntry) -> Option<Arc<dyn OcrProvider>> {
    let manifest = entry.record.manifest.provides.ocr.as_ref()?;
    let (supported, defaults) = ocr_platforms(&manifest.platforms);
    let meta = OcrProviderMeta {
        id: override_key(&entry.record.manifest.id),
        name: entry.record.manifest.name.clone(),
        supported_platforms: supported,
        default_platforms: defaults,
        priority: manifest.priority,
    };
    Some(Arc::new(WasmOcrProvider {
        host,
        plugin_id: entry.record.manifest.id.clone(),
        meta,
    }))
}

pub(super) fn override_key(plugin_id: &str) -> String {
    plugin_id.trim().to_ascii_lowercase()
}

fn preview_platforms(names: &[String]) -> (Vec<PreviewPlatform>, Vec<PreviewPlatform>) {
    let supported = vec![
        PreviewPlatform::Macos,
        PreviewPlatform::Linux,
        PreviewPlatform::Windows,
    ];
    let defaults = if names.is_empty() {
        supported.clone()
    } else {
        names
            .iter()
            .filter_map(|name| parse_preview(name))
            .collect()
    };
    (supported, defaults)
}

fn ocr_platforms(names: &[String]) -> (Vec<HostOs>, Vec<HostOs>) {
    let supported = vec![HostOs::Macos, HostOs::Linux, HostOs::Windows];
    let defaults = if names.is_empty() {
        supported.clone()
    } else {
        names
            .iter()
            .filter_map(|name| parse_host_os(name))
            .collect()
    };
    (supported, defaults)
}

fn parse_preview(name: &str) -> Option<PreviewPlatform> {
    match name.trim().to_ascii_lowercase().as_str() {
        "macos" | "mac" | "darwin" => Some(PreviewPlatform::Macos),
        "linux" => Some(PreviewPlatform::Linux),
        "windows" | "win32" => Some(PreviewPlatform::Windows),
        _ => None,
    }
}

fn parse_host_os(name: &str) -> Option<HostOs> {
    match name.trim().to_ascii_lowercase().as_str() {
        "macos" | "mac" | "darwin" => Some(HostOs::Macos),
        "linux" => Some(HostOs::Linux),
        "windows" | "win32" => Some(HostOs::Windows),
        _ => None,
    }
}

fn clean_exts(extensions: &[String]) -> Vec<String> {
    extensions
        .iter()
        .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|ext| !ext.is_empty())
        .collect()
}
