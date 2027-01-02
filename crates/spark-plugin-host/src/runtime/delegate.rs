//! Cross-plugin preview and OCR calls.
//!
//! Guest imports dispatch here asynchronously. Host-side `PreviewProvider::render` runs on
//! `spark-preview`'s blocking thread and uses the runtime handle captured when the host started.
//! Delegated stores are depth 1 and may read only the canonical file (plus `$CACHE` when granted).

use std::cmp::Reverse;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use spark_cap_media::ocr::{OcrProvider, OcrProviderMeta};
use spark_plugin_sdk::util::host_os;
use spark_preview::{FilePreview, PreviewPlatform, PreviewProvider, PreviewProviderMeta};
use tokio_util::sync::CancellationToken;

use super::cache::CompiledPlugin;
use super::epoch::CancelOnDrop;
use super::mapping::preview_from_wit;
use super::setup::{lock, wt};
use super::store::{CallContext, open_store_with};
use super::{HostInner, PluginEntry};

pub(super) const PREVIEW_TIMEOUT: Duration = Duration::from_millis(800);
pub(super) const OCR_TIMEOUT: Duration = Duration::from_secs(5);

impl HostInner {
    pub(super) async fn invoke_preview_delegated(
        self: &Arc<Self>,
        plugin_id: &str,
        path: &Path,
        page: u32,
        cancel: CancellationToken,
    ) -> anyhow::Result<Option<FilePreview>> {
        let call_cancel = cancel.child_token();
        let _guard = CancelOnDrop(call_cancel.clone());
        let call = self.invoke_preview_call(plugin_id, path, page, call_cancel);
        match tokio::time::timeout(PREVIEW_TIMEOUT, call).await {
            Ok(result) => result,
            Err(_) => anyhow::bail!("preview timed out"),
        }
    }

    pub(super) async fn invoke_ocr_delegated(
        self: &Arc<Self>,
        plugin_id: &str,
        path: &Path,
        cancel: CancellationToken,
    ) -> anyhow::Result<Option<String>> {
        let call_cancel = cancel.child_token();
        let _guard = CancelOnDrop(call_cancel.clone());
        let call = self.invoke_ocr_call(plugin_id, path, call_cancel);
        match tokio::time::timeout(OCR_TIMEOUT, call).await {
            Ok(result) => result,
            Err(_) => anyhow::bail!("ocr timed out"),
        }
    }

    async fn invoke_preview_call(
        self: &Arc<Self>,
        plugin_id: &str,
        path: &Path,
        page: u32,
        cancel: CancellationToken,
    ) -> anyhow::Result<Option<FilePreview>> {
        let (entry, compiled) = self.prepare_call(plugin_id).await?;
        let ctx = delegated_context(path);
        let mut store = open_store_with(self, &entry, &cancel, ctx);
        let instance = wt(compiled.pre.instantiate_async(&mut store).await)?;
        let owned = path.display().to_string();
        let (output,) = wt(instance
            .func_preview_file()
            .call_async(&mut store, (owned.as_str(), page))
            .await)?;
        Ok(output.map_err(anyhow::Error::msg)?.map(preview_from_wit))
    }

    async fn invoke_ocr_call(
        self: &Arc<Self>,
        plugin_id: &str,
        path: &Path,
        cancel: CancellationToken,
    ) -> anyhow::Result<Option<String>> {
        let (entry, compiled) = self.prepare_call(plugin_id).await?;
        let ctx = delegated_context(path);
        let mut store = open_store_with(self, &entry, &cancel, ctx);
        let instance = wt(compiled.pre.instantiate_async(&mut store).await)?;
        let owned = path.display().to_string();
        let (output,) = wt(instance
            .func_ocr_image()
            .call_async(&mut store, (owned.as_str(),))
            .await)?;
        output.map_err(anyhow::Error::msg)
    }

    async fn prepare_call(
        self: &Arc<Self>,
        plugin_id: &str,
    ) -> anyhow::Result<(Arc<PluginEntry>, CompiledPlugin)> {
        let entry = self
            .find_entry(plugin_id)
            .ok_or_else(|| anyhow::anyhow!("unknown plugin `{plugin_id}`"))?;
        let compiled = self.load_compiled_entry(&entry).await?;
        Ok((entry, compiled))
    }

    pub(super) async fn dispatch_preview(
        self: &Arc<Self>,
        path: &Path,
        page: u32,
        cancel: &CancellationToken,
    ) -> Result<FilePreview, String> {
        let registry = self.preview_registry();
        let platform = PreviewPlatform::current();
        let mut rows = registry.list_providers(platform);
        rows.retain(|row| row.enabled && claims_preview(row, path));
        rows.sort_by_key(|row| Reverse(row.priority));
        for row in rows {
            if row.id.starts_with("builtin:") {
                if let Some(preview) = render_builtin(&row.id, path, page) {
                    return Ok(preview);
                }
                continue;
            }
            if !self.is_wasm_preview(&row.id) {
                continue;
            }
            let child = cancel.child_token();
            match self
                .invoke_preview_delegated(&row.id, path, page, child)
                .await
            {
                Ok(Some(preview)) => return Ok(preview),
                Ok(None) => continue,
                Err(err) => return Err(err.to_string()),
            }
        }
        Ok(empty_preview(path))
    }

    pub(super) async fn dispatch_ocr(
        self: &Arc<Self>,
        path: &Path,
        cancel: &CancellationToken,
    ) -> Result<String, String> {
        if let Some(fixture) = spark_core::bdd_fixture::active()
            && let Some(text) = fixture.ocr_text()
        {
            return Ok(text);
        }
        let registry = self.ocr_registry();
        let Some(provider) = registry.select(host_os()) else {
            return Err("no OCR provider is enabled on this operating system".to_string());
        };
        let id = provider.meta().id.clone();
        if self.is_wasm_ocr(&id) {
            let child = cancel.child_token();
            return self
                .invoke_ocr_delegated(&id, path, child)
                .await
                .map_err(|err| err.to_string())?
                .ok_or_else(|| "ocr provider returned none".to_string());
        }
        let owned = path.to_path_buf();
        tokio::task::spawn_blocking(move || provider.recognize_file(&owned))
            .await
            .map_err(|err| err.to_string())?
            .map_err(|err| err.to_string())
    }

    fn is_wasm_preview(&self, plugin_id: &str) -> bool {
        self.find_entry(plugin_id)
            .is_some_and(|entry| entry.record.manifest.provides.preview.is_some())
    }

    fn is_wasm_ocr(&self, plugin_id: &str) -> bool {
        self.find_entry(plugin_id)
            .is_some_and(|entry| entry.record.manifest.provides.ocr.is_some())
    }
}

fn delegated_context(path: &Path) -> CallContext {
    CallContext {
        depth: 1,
        delegated_read_path: Some(path.to_path_buf()),
    }
}

pub(super) fn drive_blocking<F>(host: &HostInner, future: F) -> anyhow::Result<F::Output>
where
    F: Future + Send,
    F::Output: Send,
{
    if let Ok(current) = tokio::runtime::Handle::try_current() {
        return std::thread::scope(|scope| {
            scope
                .spawn(|| current.block_on(future))
                .join()
                .map_err(|_| anyhow::anyhow!("blocking plugin provider task panicked"))
        });
    }
    if let Some(handle) = lock(&host.runtime_handle).clone() {
        return Ok(handle.block_on(future));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("create plugin provider runtime")?;
    Ok(runtime.block_on(future))
}

pub(super) struct WasmPreviewProvider {
    pub host: Arc<HostInner>,
    pub plugin_id: String,
    pub meta: PreviewProviderMeta,
}

impl PreviewProvider for WasmPreviewProvider {
    fn meta(&self) -> &PreviewProviderMeta {
        &self.meta
    }

    fn render(&self, path: &Path, page: u32) -> Option<FilePreview> {
        let host = Arc::clone(&self.host);
        let plugin_id = self.plugin_id.clone();
        let path = path.to_path_buf();
        let future = async move {
            let cancel = host.scope_token.child_token();
            host.invoke_preview_delegated(&plugin_id, &path, page, cancel)
                .await
        };
        match drive_blocking(&self.host, future) {
            Ok(Ok(preview)) => preview,
            Ok(Err(err)) | Err(err) => {
                eprintln!("spark-plugin-host: preview provider failed: {err:#}");
                None
            }
        }
    }
}

pub(super) struct WasmOcrProvider {
    pub host: Arc<HostInner>,
    pub plugin_id: String,
    pub meta: OcrProviderMeta,
}

impl OcrProvider for WasmOcrProvider {
    fn meta(&self) -> &OcrProviderMeta {
        &self.meta
    }

    fn recognize_file(&self, path: &Path) -> anyhow::Result<String> {
        let host = Arc::clone(&self.host);
        let plugin_id = self.plugin_id.clone();
        let path = path.to_path_buf();
        let future = async move {
            let cancel = host.scope_token.child_token();
            host.invoke_ocr_delegated(&plugin_id, &path, cancel).await
        };
        let text = drive_blocking(&self.host, future)??;
        text.ok_or_else(|| anyhow::anyhow!("ocr provider returned none"))
    }
}

fn claims_preview(row: &spark_preview::PreviewProviderStatus, path: &Path) -> bool {
    if row.filenames.is_empty() && row.extensions.is_empty() {
        return true;
    }
    if let Some(name) = path.file_name().and_then(|item| item.to_str())
        && row.filenames.iter().any(|candidate| candidate == name)
    {
        return true;
    }
    let Some(ext) = path.extension().and_then(|item| item.to_str()) else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    row.extensions.iter().any(|candidate| candidate == &ext)
}

fn render_builtin(id: &str, path: &Path, page: u32) -> Option<FilePreview> {
    let mut registry = spark_preview::PreviewRegistry::with_builtin_defaults();
    for row in registry.list_providers(PreviewPlatform::current()) {
        if row.id != id {
            registry.set_override(row.id, Some(false));
        }
    }
    let preview = registry.render(path, page);
    let missed = preview.kind == "error"
        && (preview.summary.contains("No preview provider")
            || preview.summary.starts_with("Unable to read"));
    if missed { None } else { Some(preview) }
}

fn empty_preview(path: &Path) -> FilePreview {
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
        summary: "No preview provider produced a result".to_string(),
        ..FilePreview::default()
    }
}
