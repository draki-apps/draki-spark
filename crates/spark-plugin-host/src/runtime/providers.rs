use std::path::Path;
use std::sync::Arc;

use spark_cap_media::ocr::{OcrProvider, OcrProviderMeta, OcrRegistry};
use spark_plugin_sdk::util::HostOs;
use spark_preview::{
    FilePreview, PreviewPlatform, PreviewProvider, PreviewProviderMeta, PreviewRegistry,
};

use super::depth::{self, OcrGuard, PreviewGuard};
use super::invoke::imports_v2;
use super::mapping::preview_from_wit;
use super::setup::{lock, wt};
use super::store::open_store;
use super::{HostInner, PluginEntry, SparkPlugin, WasmPluginHost};

impl WasmPluginHost {
    pub fn preview_providers(&self) -> Vec<Arc<dyn PreviewProvider>> {
        self.inner.preview_providers()
    }

    pub fn build_preview_registry(&self) -> PreviewRegistry {
        self.inner.build_preview_registry()
    }

    pub fn build_ocr_registry(&self) -> OcrRegistry {
        self.inner.build_ocr_registry()
    }
}

impl HostInner {
    pub(super) fn preview_providers(self: &Arc<Self>) -> Vec<Arc<dyn PreviewProvider>> {
        lock(&self.plugins)
            .iter()
            .filter_map(|entry| preview_provider(Arc::clone(self), entry))
            .collect()
    }

    pub(super) fn build_preview_registry(self: &Arc<Self>) -> PreviewRegistry {
        let mut registry = PreviewRegistry::with_builtin_defaults();
        for provider in self.preview_providers() {
            registry.register(provider);
        }
        registry.set_overrides(lock(&self.user_overrides).clone());
        registry
    }

    pub(super) fn build_ocr_registry(self: &Arc<Self>) -> OcrRegistry {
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

    pub(super) fn find_entry(&self, plugin_id: &str) -> Option<PluginEntry> {
        lock(&self.plugins)
            .iter()
            .find(|entry| entry.record.manifest.id.eq_ignore_ascii_case(plugin_id))
            .cloned()
    }

    pub(super) async fn invoke_preview(
        self: &Arc<Self>,
        plugin_id: &str,
        path: &Path,
        page: u32,
    ) -> anyhow::Result<Option<FilePreview>> {
        let entry = self
            .find_entry(plugin_id)
            .ok_or_else(|| anyhow::anyhow!("unknown plugin `{plugin_id}`"))?;
        let component = self.load_component(&entry.record.wasm_path).await?;
        if !imports_v2(&self.engine, &component) {
            anyhow::bail!("preview export requires draki:spark-plugin@0.2.0");
        }
        let cancel = self.scope_token.child_token();
        let mut store = open_store(self, &entry, &cancel);
        let instance =
            wt(SparkPlugin::instantiate_async(&mut store, &component, &self.linker).await)?;
        let path = path.display().to_string();
        let (output,) = wt(instance
            .func_preview_file()
            .call_async(&mut store, (path.as_str(), page))
            .await)?;
        Ok(output.map_err(anyhow::Error::msg)?.map(preview_from_wit))
    }

    pub(super) async fn invoke_ocr(
        self: &Arc<Self>,
        plugin_id: &str,
        path: &Path,
    ) -> anyhow::Result<Option<String>> {
        let entry = self
            .find_entry(plugin_id)
            .ok_or_else(|| anyhow::anyhow!("unknown plugin `{plugin_id}`"))?;
        let component = self.load_component(&entry.record.wasm_path).await?;
        if !imports_v2(&self.engine, &component) {
            anyhow::bail!("ocr export requires draki:spark-plugin@0.2.0");
        }
        let cancel = self.scope_token.child_token();
        let mut store = open_store(self, &entry, &cancel);
        let instance =
            wt(SparkPlugin::instantiate_async(&mut store, &component, &self.linker).await)?;
        let path = path.display().to_string();
        let (output,) = wt(instance
            .func_ocr_image()
            .call_async(&mut store, (path.as_str(),))
            .await)?;
        output.map_err(anyhow::Error::msg)
    }
}

struct WasmPreviewProvider {
    host: Arc<HostInner>,
    plugin_id: String,
    meta: PreviewProviderMeta,
}

impl PreviewProvider for WasmPreviewProvider {
    fn meta(&self) -> &PreviewProviderMeta {
        &self.meta
    }

    fn render(&self, path: &Path, page: u32) -> Option<FilePreview> {
        if depth::preview_depth() >= 1 {
            return None;
        }
        let _guard = PreviewGuard::enter();
        let host = Arc::clone(&self.host);
        let plugin_id = self.plugin_id.clone();
        let path = path.to_path_buf();
        match depth::block_on(async move { host.invoke_preview(&plugin_id, &path, page).await }) {
            Ok(preview) => preview,
            Err(err) => {
                eprintln!("spark-plugin-host: preview provider failed: {err:#}");
                None
            }
        }
    }
}

struct WasmOcrProvider {
    host: Arc<HostInner>,
    plugin_id: String,
    meta: OcrProviderMeta,
}

impl OcrProvider for WasmOcrProvider {
    fn meta(&self) -> &OcrProviderMeta {
        &self.meta
    }

    fn recognize_file(&self, path: &Path) -> anyhow::Result<String> {
        if depth::ocr_depth() >= 1 {
            anyhow::bail!("ocr recursion limit");
        }
        let _guard = OcrGuard::enter();
        let host = Arc::clone(&self.host);
        let plugin_id = self.plugin_id.clone();
        let path = path.to_path_buf();
        let text = depth::block_on(async move { host.invoke_ocr(&plugin_id, &path).await })?;
        text.ok_or_else(|| anyhow::anyhow!("ocr provider returned none"))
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
