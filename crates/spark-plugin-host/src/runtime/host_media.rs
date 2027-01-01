use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::StoreState;
use super::draki::spark_plugin::types::PreviewDocument;
use super::mapping::preview_to_wit;

impl StoreState {
    pub(super) async fn preview_path(
        &mut self,
        path: &str,
        page: u32,
    ) -> Result<PreviewDocument, String> {
        self.require_cap("preview:read")?;
        if self.call_ctx.depth >= 1 {
            return Err("cross-plugin recursion limit".to_string());
        }
        self.ensure_scope_path(path)?;
        let canonical = std::fs::canonicalize(path).map_err(|err| err.to_string())?;
        let host = std::sync::Arc::clone(&self.host);
        let cancel = self.cancel.clone();
        let preview = host.dispatch_preview(&canonical, page, &cancel).await?;
        Ok(preview_to_wit(preview))
    }

    pub(super) async fn recognize_image(&mut self, path: &str) -> Result<String, String> {
        self.require_cap("media:ocr")?;
        if self.call_ctx.depth >= 1 {
            return Err("cross-plugin recursion limit".to_string());
        }
        self.ensure_scope_path(path)?;
        let canonical = std::fs::canonicalize(path).map_err(|err| err.to_string())?;
        let host = std::sync::Arc::clone(&self.host);
        let cancel = self.cancel.clone();
        host.dispatch_ocr(&canonical, &cancel).await
    }

    pub(super) async fn capture_region(&mut self) -> Result<Option<String>, String> {
        self.require_cap("media:capture")?;
        spark_cap_media::capture_screen_region_png(self.cancel.clone())
            .await
            .map(|path| path.map(|path| path.display().to_string()))
            .map_err(|err| err.to_string())
    }

    pub(super) async fn pick_color(&mut self) -> Result<Option<String>, String> {
        self.require_cap("media:eyedropper")?;
        spark_cap_media::pick_screen_color(&self.cancel)
            .await
            .map_err(|err| err.to_string())
    }

    pub(super) async fn pdf_operation(
        &mut self,
        op: &str,
        args_json: &str,
    ) -> Result<String, String> {
        self.require_cap("media:pdf")?;
        match op {
            "merge" => self.merge_pdfs(args_json).await,
            "extract-text" => self.extract_pdf(args_json).await,
            "export-png" => self.export_pdf(args_json).await,
            other => Err(format!("unsupported pdf op `{other}`")),
        }
    }

    async fn merge_pdfs(&mut self, args_json: &str) -> Result<String, String> {
        self.require_cap("fs:write")?;
        let args: MergeArgs = serde_json::from_str(args_json).map_err(|err| err.to_string())?;
        if args.inputs.len() < 2 || args.output.trim().is_empty() {
            return Err("merge requires inputs and output".to_string());
        }
        for path in &args.inputs {
            self.ensure_scope_path(path)?;
        }
        self.deny_delegated_write(&args.output)?;
        let output = self.ensure_write_path(&args.output)?;
        let inputs: Vec<PathBuf> = args.inputs.iter().map(PathBuf::from).collect();
        let cancel = self.cancel.clone();
        spark_cap_media::merge_pdfs(&inputs, &output, &cancel)
            .await
            .map(|()| "ok".to_string())
            .map_err(|err| err.to_string())
    }

    async fn extract_pdf(&mut self, args_json: &str) -> Result<String, String> {
        let args: PathArgs = serde_json::from_str(args_json).map_err(|err| err.to_string())?;
        self.ensure_scope_path(&args.path)?;
        let cancel = self.cancel.clone();
        spark_cap_media::extract_pdf_text(Path::new(&args.path), &cancel)
            .await
            .map_err(|err| err.to_string())
    }

    async fn export_pdf(&mut self, args_json: &str) -> Result<String, String> {
        self.require_cap("fs:write")?;
        let args: ExportArgs = serde_json::from_str(args_json).map_err(|err| err.to_string())?;
        if args.output_dir.trim().is_empty() {
            return Err("export requires output_dir".to_string());
        }
        self.ensure_scope_path(&args.path)?;
        self.deny_delegated_write(&args.output_dir)?;
        let output_dir = self.ensure_write_path(&args.output_dir)?;
        let cancel = self.cancel.clone();
        let pages = spark_cap_media::export_pdf_pages_png(
            Path::new(&args.path),
            &args.pages,
            &output_dir,
            &cancel,
        )
        .await
        .map_err(|err| err.to_string())?;
        Ok(pages.to_string())
    }
}

#[derive(Deserialize)]
struct MergeArgs {
    inputs: Vec<String>,
    output: String,
}

#[derive(Deserialize)]
struct PathArgs {
    path: String,
}

#[derive(Deserialize)]
struct ExportArgs {
    path: String,
    #[serde(default)]
    pages: String,
    #[serde(alias = "dest_dir")]
    output_dir: String,
}

#[cfg(test)]
mod tests {
    use tokio_util::sync::CancellationToken;

    use crate::runtime::WasmPluginHost;
    use crate::runtime::store::open_store;

    const NO_WRITE_MANIFEST: &str = r##"
id = "pdf-ro"
name = "PDF ReadOnly"
version = "0.2.0"
description = "media:pdf without fs:write"
entry = "pdf_ro.wasm"
trigger = "pdfro"
icon_key = "plugin"
accent_hex = "#111111"
placeholder = "pdf"

[permissions]
capabilities = ["fs:read", "media:pdf"]
allowed_paths = ["__ROOT__"]
max_memory_mb = 32
"##;

    const WITH_WRITE_MANIFEST: &str = r##"
id = "pdf-rw"
name = "PDF ReadWrite"
version = "0.2.0"
description = "media:pdf with fs:write"
entry = "pdf_rw.wasm"
trigger = "pdfrw"
icon_key = "plugin"
accent_hex = "#111111"
placeholder = "pdf"

[permissions]
capabilities = ["fs:read", "fs:write", "media:pdf"]
allowed_paths = ["__ROOT__", "$CONFIG"]
max_memory_mb = 32
"##;

    fn host_with(
        id: &str,
        manifest: &str,
    ) -> (tempfile::TempDir, std::path::PathBuf, WasmPluginHost) {
        let root = tempfile::tempdir().unwrap();
        let work = root.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let plugin_dir = root.path().join(id);
        std::fs::create_dir_all(&plugin_dir).unwrap();
        let body = manifest.replace("__ROOT__", &work.display().to_string());
        std::fs::write(plugin_dir.join("spark-plugin.toml"), body).unwrap();
        let host = WasmPluginHost::new(
            vec![plugin_dir],
            root.path().join("cache"),
            root.path().join("data"),
        )
        .unwrap();
        (root, work, host)
    }

    #[tokio::test]
    async fn merge_and_export_pdf_reject_missing_fs_write_capability() {
        let (_root, work, host) = host_with("pdf-ro", NO_WRITE_MANIFEST);
        let a = work.join("a.pdf");
        let b = work.join("b.pdf");
        let out = work.join("merged.pdf");
        let out_dir = work.join("pages");
        std::fs::write(&a, b"%PDF-1.4").unwrap();
        std::fs::write(&b, b"%PDF-1.4").unwrap();
        let entry = host.find_plugin("pdf-ro").unwrap();
        let mut store = open_store(&host.inner, &entry, &CancellationToken::new());

        let merge_payload = serde_json::json!({
            "inputs": [a, b],
            "output": out,
        })
        .to_string();
        let err = store
            .data_mut()
            .pdf_operation("merge", &merge_payload)
            .await
            .unwrap_err();
        assert!(err.contains("fs:write"), "expected fs:write denial: {err}");

        let export_payload = serde_json::json!({
            "path": work.join("a.pdf"),
            "pages": "1",
            "output_dir": out_dir,
        })
        .to_string();
        let err = store
            .data_mut()
            .pdf_operation("export-png", &export_payload)
            .await
            .unwrap_err();
        assert!(err.contains("fs:write"), "expected fs:write denial: {err}");
    }

    #[tokio::test]
    async fn merge_and_export_pdf_reject_delegated_and_credential_writes() {
        let (root, work, host) = host_with("pdf-rw", WITH_WRITE_MANIFEST);
        let a = work.join("a.pdf");
        let b = work.join("b.pdf");
        std::fs::write(&a, b"%PDF-1.4").unwrap();
        std::fs::write(&b, b"%PDF-1.4").unwrap();

        let entry = host.find_plugin("pdf-rw").unwrap();
        let mut store = open_store(&host.inner, &entry, &CancellationToken::new());

        // Credential output under $CONFIG (`webdav.json`) must be blocked by Intent::Write.
        let cred_out = root.path().join("data").join("webdav.json");
        let cred_payload = serde_json::json!({
            "inputs": [a, b],
            "output": cred_out,
        })
        .to_string();
        let err = store
            .data_mut()
            .pdf_operation("merge", &cred_payload)
            .await
            .unwrap_err();
        assert!(
            err.contains("credential"),
            "expected credential block: {err}"
        );

        // Overwriting a delegated read file via merge_pdfs or export_pdf is forbidden.
        store.data_mut().call_ctx.delegated_read_path = Some(a.clone());
        let delegated_merge = serde_json::json!({
            "inputs": [a, a],
            "output": a,
        })
        .to_string();
        let err = store
            .data_mut()
            .pdf_operation("merge", &delegated_merge)
            .await
            .unwrap_err();
        assert!(err.contains("delegated file"), "got {err}");

        let delegated_export = serde_json::json!({
            "path": a,
            "pages": "1",
            "output_dir": a,
        })
        .to_string();
        let err = store
            .data_mut()
            .pdf_operation("export-png", &delegated_export)
            .await
            .unwrap_err();
        assert!(err.contains("delegated file"), "got {err}");
    }
}
