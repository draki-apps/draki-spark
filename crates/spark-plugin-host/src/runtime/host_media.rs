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
        let args: MergeArgs = serde_json::from_str(args_json).map_err(|err| err.to_string())?;
        if args.inputs.len() < 2 || args.output.trim().is_empty() {
            return Err("merge requires inputs and output".to_string());
        }
        for path in args.inputs.iter().chain(std::iter::once(&args.output)) {
            self.ensure_scope_path(path)?;
        }
        let inputs: Vec<PathBuf> = args.inputs.iter().map(PathBuf::from).collect();
        let output = PathBuf::from(&args.output);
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
        let args: ExportArgs = serde_json::from_str(args_json).map_err(|err| err.to_string())?;
        self.ensure_scope_path(&args.path)?;
        self.ensure_scope_path(&args.output_dir)?;
        let cancel = self.cancel.clone();
        let pages = spark_cap_media::export_pdf_pages_png(
            Path::new(&args.path),
            &args.pages,
            Path::new(&args.output_dir),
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
