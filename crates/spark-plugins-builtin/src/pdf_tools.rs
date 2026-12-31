//! Cross-platform PDF merge, text extraction with OCR fallback, and PNG export.
//!
//! Every external tool receives paths as argv. JavaScript source never contains a path.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use spark_core::{
    ItemAction, ItemKind, NamedAction, PluginActionOutcome, QueryContext, SearchItem,
};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub const MAX_PDF_INPUT_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_EXPORT_PAGES: u32 = 100;
pub const MAX_MERGE_FILES: usize = 64;

const MAX_OCR_PAGES: u32 = 20;
const MIN_EXTRACTED_CHARS: usize = 20;
const TOOL_TIMEOUT: Duration = Duration::from_secs(120);
const TOOL_HINT_PREFIX: &str = "tool-missing: ";
const PDF_KEYWORDS: &[&str] = &[
    "merge pdf",
    "合并pdf",
    "合并",
    "pdf text",
    "提取文字",
    "pdf ocr",
    "pdf png",
    "pdf转图",
    "导出图片",
    "split pdf",
    "拆分pdf",
];

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "pdf-tools",
    name: "PDF Toolkit",
    description: "Merge PDFs, extract text with OCR fallback, and export PDF pages to PNG",
    trigger: "pdf",
    icon_key: "file",
    accent_hex: "#EF4444",
    category: "Files",
    placeholder: "Merge selected PDFs, extract text/OCR, or export pages as PNG",
    debounce_ms: 20,
};

#[cfg(target_os = "macos")]
const AUTOMATOR_JOIN: &str =
    "/System/Library/Automator/Combine PDF Pages.action/Contents/MacOS/join";

#[cfg(target_os = "macos")]
pub(crate) const PDFKIT_MERGE_SCRIPT: &str = r#"function run(argv) {
  ObjC.import("PDFKit");
  if (argv.length < 2) {
    throw new Error("need inputs and an output path");
  }
  var output = argv[argv.length - 1];
  var first = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0]));
  if (!first || (first.isNil && first.isNil())) {
    throw new Error("open failed");
  }
  var insert = first["insertPage:atIndex:"];
  if (typeof insert !== "function") {
    throw new Error("PDFKit insert is unavailable");
  }
  for (var i = 1; i < argv.length - 1; i++) {
    var source = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[i]));
    if (!source || (source.isNil && source.isNil())) {
      throw new Error("open failed");
    }
    var count = Number(source.pageCount);
    for (var page = 0; page < count; page++) {
      insert.call(first, source.pageAtIndex(page), first.pageCount);
    }
  }
  var wrote = first.writeToFile(output);
  if (!wrote) {
    throw new Error("write failed");
  }
  return "ok";
}
"#;

#[cfg(target_os = "macos")]
pub(crate) const PDFKIT_TEXT_SCRIPT: &str = r#"function run(argv) {
  ObjC.import("PDFKit");
  var doc = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0]));
  if (!doc || (doc.isNil && doc.isNil())) {
    throw new Error("open failed");
  }
  var count = Number(doc.pageCount);
  var raw = doc.string;
  var text = "";
  if (!(raw === null || raw === undefined)) {
    var unwrapped = ObjC.unwrap(raw);
    if (!(unwrapped === null || unwrapped === undefined)) {
      text = String(unwrapped);
    }
  }
  return String(count) + "\n" + text;
}
"#;

#[cfg(target_os = "macos")]
const PDFKIT_COUNT_SCRIPT: &str = r#"function run(argv) {
  ObjC.import("PDFKit");
  var doc = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0]));
  if (!doc || (doc.isNil && doc.isNil())) {
    throw new Error("open failed");
  }
  return String(Number(doc.pageCount));
}
"#;

#[derive(Clone)]
pub struct PdfToolsPlugin {
    state: Arc<PdfToolsState>,
}

struct PdfToolsState {
    active_dir: Mutex<Option<PathBuf>>,
    selected_files: Mutex<Vec<PathBuf>>,
}

impl PdfToolsPlugin {
    pub fn new() -> Self {
        Self {
            state: Arc::new(PdfToolsState {
                active_dir: Mutex::new(None),
                selected_files: Mutex::new(Vec::new()),
            }),
        }
    }

    pub fn set_active_context(&self, active_dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        *util::lock(&self.state.active_dir) = active_dir;
        *util::lock(&self.state.selected_files) = selected_files;
    }

    pub fn matches_global_query(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() || !contains_pdf_keyword(query) {
            return false;
        }
        let selected = util::lock(&self.state.selected_files);
        if selected.iter().any(|path| is_pdf_path(path)) {
            return true;
        }
        !explicit_pdf_tokens(query).is_empty()
    }

    pub async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let Route::Active { triggered, text } = route(ctx) else {
            return Vec::new();
        };
        if !triggered && !self.matches_global_query(&text) {
            return Vec::new();
        }
        let (active_dir, selected) = self.snapshot();
        let inputs = match collect_pdfs(active_dir.as_deref(), &selected, &text) {
            Ok(inputs) => inputs,
            Err(message) => {
                return vec![hint_item(
                    "pdf-tools:hint:input",
                    input_hint_title(&message),
                    &message,
                )];
            }
        };
        items_for(&inputs, page_spec_from_text(&text))
    }

    pub async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let result = match action_id {
            "hint" => Ok(util::outcome(
                "Select PDFs, then merge them, extract text, or export pages as PNG.",
                false,
            )),
            "merge" => merge_action(payload, cancel).await,
            "extract" => file_action(payload, cancel, FileMode::Copy).await,
            "save-text" => file_action(payload, cancel, FileMode::Save).await,
            "export-png" => export_action(payload, cancel).await,
            other => anyhow::bail!("unsupported pdf action `{other}`"),
        };
        match result {
            Ok(outcome) => Ok(outcome),
            Err(err) => {
                if let Some(message) = tool_hint(&err) {
                    Ok(util::outcome(message, false))
                } else {
                    Err(err)
                }
            }
        }
    }

    fn snapshot(&self) -> (Option<PathBuf>, Vec<PathBuf>) {
        let active_dir = util::lock(&self.state.active_dir).clone();
        let selected_files = util::lock(&self.state.selected_files).clone();
        (active_dir, selected_files)
    }
}

impl BuiltinPlugin for PdfToolsPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

enum Route {
    Ignore,
    Active { triggered: bool, text: String },
}

fn route(ctx: &QueryContext) -> Route {
    match util::normalized_trigger(ctx) {
        Some(trigger) if trigger.eq_ignore_ascii_case(META.trigger) => Route::Active {
            triggered: true,
            text: util::search_text(ctx).to_owned(),
        },
        Some(_) => Route::Ignore,
        None => {
            let raw = ctx.raw_query.trim();
            let text = if raw.is_empty() {
                util::search_text(ctx).to_owned()
            } else {
                raw.to_owned()
            };
            Route::Active {
                triggered: false,
                text,
            }
        }
    }
}

fn contains_pdf_keyword(query: &str) -> bool {
    let folded = query.to_ascii_lowercase();
    PDF_KEYWORDS
        .iter()
        .any(|keyword| folded.contains(&keyword.to_ascii_lowercase()))
}

fn collect_pdfs(
    active_dir: Option<&Path>,
    selected: &[PathBuf],
    text: &str,
) -> Result<Vec<PathBuf>, String> {
    let selected_pdfs: Vec<PathBuf> = selected
        .iter()
        .filter(|path| is_pdf_path(path))
        .cloned()
        .collect();
    let paths = if !selected_pdfs.is_empty() {
        selected_pdfs
    } else {
        explicit_pdf_tokens(text)
            .into_iter()
            .map(|token| resolve_path(&token, active_dir))
            .collect()
    };
    validate_pdfs(&paths)
}

fn validate_pdfs(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut pdfs = Vec::new();
    for path in paths {
        if !is_pdf_path(path) {
            continue;
        }
        pdf_file_issue(path)?;
        pdfs.push(path.clone());
        if pdfs.len() > MAX_MERGE_FILES {
            return Err(format!("Select at most {MAX_MERGE_FILES} PDFs"));
        }
    }
    Ok(pdfs)
}

fn pdf_file_issue(path: &Path) -> Result<(), String> {
    if !is_pdf_path(path) {
        return Err(format!("{} is not a PDF", display_name(path)));
    }
    match fs::metadata(path) {
        Ok(meta) if !meta.is_file() => Err(format!("{} is not a file", display_name(path))),
        Ok(meta) if meta.len() > MAX_PDF_INPUT_BYTES => {
            Err(format!("{} is larger than 256 MiB", display_name(path)))
        }
        Ok(_) => Ok(()),
        Err(err) => Err(format!("Cannot read {}: {err}", path.display())),
    }
}

fn validate_pdf_file(path: &Path) -> anyhow::Result<()> {
    pdf_file_issue(path).map_err(|message| anyhow::anyhow!(message))
}

fn input_hint_title(message: &str) -> &'static str {
    if message.contains("256 MiB") {
        "PDF is too large"
    } else if message.contains("at most") {
        "Too many PDFs"
    } else {
        "Cannot use that PDF"
    }
}

fn items_for(inputs: &[PathBuf], spec: Result<Option<String>, PageRangeError>) -> Vec<SearchItem> {
    let mut items = match inputs.len() {
        0 => vec![hint_item(
            "pdf-tools:hint:empty",
            "Select PDF files",
            "Select one or more .pdf files, or include a .pdf path",
        )],
        count if count >= 2 => vec![merge_item(inputs)],
        _ => {
            let mut rows = vec![extract_item(&inputs[0])];
            match spec {
                Ok(spec) => rows.push(export_item(&inputs[0], spec.as_deref())),
                Err(PageRangeError) => rows.push(hint_item(
                    "pdf-tools:hint:pages",
                    "Invalid page range",
                    "Use all, 1, 2-5, or 1,3-5. Zero and reversed ranges are rejected",
                )),
            }
            rows
        }
    };
    util::sort_items(&mut items);
    items
}

fn merge_item(inputs: &[PathBuf]) -> SearchItem {
    let directory = inputs
        .first()
        .and_then(|path| path.parent())
        .unwrap_or_else(|| Path::new("."));
    let output = merged_pdf_path(directory);
    let names = inputs
        .iter()
        .map(|path| display_name(path))
        .collect::<Vec<_>>()
        .join(", ");
    item(ItemSpec {
        id: format!("pdf-tools:merge:{}", output.display()),
        title: format!("Merge {} PDFs", inputs.len()),
        subtitle: format!("{names} → {}", util::shorten_path(&output)),
        kind: ItemKind::File,
        badge: Some("Merge"),
        score: 3_000,
        path: Some(output.display().to_string()),
        action_id: "merge",
        payload: encode(&MergeJob {
            inputs: inputs.to_vec(),
            directory: directory.to_path_buf(),
        }),
        secondary: Vec::new(),
    })
}

fn extract_item(path: &Path) -> SearchItem {
    let payload = encode(&FileJob {
        input: path.to_path_buf(),
        pages: String::new(),
    });
    let name = display_name(path);
    item(ItemSpec {
        id: format!("pdf-tools:extract:{}", path.display()),
        title: format!("Extract Text from {name}"),
        subtitle: format!(
            "{} · copies text, with OCR for scans",
            util::shorten_path(path)
        ),
        kind: ItemKind::File,
        badge: Some("Text"),
        score: 2_000,
        path: Some(path.display().to_string()),
        action_id: "extract",
        payload: payload.clone(),
        secondary: vec![util::named(
            "save-text",
            "Save Extracted Text (.txt)",
            "",
            ItemAction::ExecutePlugin {
                plugin_id: META.id.to_owned(),
                action_id: "save-text".to_owned(),
                payload,
            },
        )],
    })
}

fn export_item(path: &Path, spec: Option<&str>) -> SearchItem {
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let folder = pages_dir_path(directory, &stem_from_path(path));
    let pages = spec.unwrap_or("").to_owned();
    let subtitle = if pages.is_empty() {
        format!("All pages → {}", util::shorten_path(&folder))
    } else {
        format!("Pages {pages} → {}", util::shorten_path(&folder))
    };
    item(ItemSpec {
        id: format!("pdf-tools:export:{}", folder.display()),
        title: "Export Pages as PNG".to_owned(),
        subtitle,
        kind: ItemKind::Directory,
        badge: Some("PNG"),
        score: 1_500,
        path: Some(folder.display().to_string()),
        action_id: "export-png",
        payload: encode(&FileJob {
            input: path.to_path_buf(),
            pages,
        }),
        secondary: vec![util::named(
            "reveal",
            "Reveal in Finder",
            "",
            ItemAction::RevealInFinder {
                path: folder.display().to_string(),
            },
        )],
    })
}

fn hint_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    item(ItemSpec {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        badge: None,
        score: 1,
        path: None,
        action_id: "hint",
        payload: String::new(),
        secondary: Vec::new(),
    })
}

struct ItemSpec {
    id: String,
    title: String,
    subtitle: String,
    kind: ItemKind,
    badge: Option<&'static str>,
    score: i64,
    path: Option<String>,
    action_id: &'static str,
    payload: String,
    secondary: Vec<NamedAction>,
}

fn item(spec: ItemSpec) -> SearchItem {
    util::draft_item(ItemDraft {
        id: spec.id,
        title: spec.title,
        subtitle: spec.subtitle,
        kind: spec.kind,
        icon_key: META.icon_key.to_owned(),
        path: spec.path,
        preview_text: None,
        badge: spec.badge.map(str::to_owned),
        score: spec.score,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: spec.action_id.to_owned(),
            payload: spec.payload,
        },
        secondary: spec.secondary,
    })
}

#[derive(Debug, Serialize, Deserialize)]
struct MergeJob {
    inputs: Vec<PathBuf>,
    directory: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileJob {
    input: PathBuf,
    #[serde(default)]
    pages: String,
}

enum FileMode {
    Copy,
    Save,
}

async fn merge_action(
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let job: MergeJob = decode(payload)?;
    let inputs = prepare_inputs(&job.inputs)?;
    if !job.directory.is_dir() {
        anyhow::bail!("output folder does not exist");
    }
    let output = merged_pdf_path(&job.directory);
    if inputs.iter().any(|input| input == &output) {
        anyhow::bail!("refusing to overwrite an input PDF");
    }
    merge_pdfs(&inputs, &output, cancel).await?;
    Ok(util::outcome(
        format!(
            "Merged {} PDFs into {}",
            inputs.len(),
            display_name(&output)
        ),
        true,
    ))
}

fn prepare_inputs(paths: &[PathBuf]) -> anyhow::Result<Vec<PathBuf>> {
    if paths.len() < 2 {
        anyhow::bail!("Select at least 2 PDFs to merge");
    }
    if paths.len() > MAX_MERGE_FILES {
        anyhow::bail!("Select at most {MAX_MERGE_FILES} PDFs");
    }
    for path in paths {
        validate_pdf_file(path)?;
    }
    Ok(paths.to_vec())
}

async fn file_action(
    payload: &str,
    cancel: &CancellationToken,
    mode: FileMode,
) -> anyhow::Result<PluginActionOutcome> {
    let job: FileJob = decode(payload)?;
    let extracted = extract_document(&job.input, cancel).await?;
    let name = display_name(&job.input);
    let copy = if extracted_char_count(&extracted.text) == 0 {
        None
    } else {
        Some(extracted.text.clone())
    };
    match mode {
        FileMode::Copy => {
            let toast = if copy.is_none() {
                format!("No text found in {name}")
            } else if extracted.used_ocr {
                format!("Copied OCR text from {name}")
            } else {
                format!("Copied text from {name}")
            };
            Ok(PluginActionOutcome {
                close_launcher: true,
                toast: Some(toast),
                copy_text: copy,
                ..PluginActionOutcome::default()
            })
        }
        FileMode::Save => {
            let parent = job
                .input
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .ok_or_else(|| anyhow::anyhow!("PDF has no parent folder"))?;
            let dest = reserve_text_file(parent, &stem_from_path(&job.input))?;
            if let Err(err) = fs::write(&dest, extracted.text.as_bytes()) {
                let _ = fs::remove_file(&dest);
                return Err(err).with_context(|| format!("write {}", dest.display()));
            }
            let label = if extracted.used_ocr {
                "Saved OCR text"
            } else {
                "Saved extracted text"
            };
            Ok(PluginActionOutcome {
                close_launcher: true,
                toast: Some(format!("{label} to {}", display_name(&dest))),
                copy_text: copy,
                ..PluginActionOutcome::default()
            })
        }
    }
}

async fn export_action(
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let job: FileJob = decode(payload)?;
    validate_pdf_file(&job.input)?;
    let total = detect_page_count(&job.input, cancel).await?;
    let spec = if job.pages.trim().is_empty() {
        "all"
    } else {
        job.pages.trim()
    };
    let pages = parse_page_range(spec, total).map_err(|_| {
        anyhow::anyhow!("Invalid page range for a {total}-page PDF. Use all, 1, 2-5, or 1,3-5")
    })?;
    if pages.is_empty() {
        anyhow::bail!("That PDF has no pages to export");
    }
    let parent = job
        .input
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!("PDF has no parent folder"))?;
    let dest = reserve_pages_dir(parent, &stem_from_path(&job.input))?;
    let written = match write_page_pngs(&job.input, &pages, &dest, cancel).await {
        Ok(count) => count,
        Err(err) => {
            let _ = fs::remove_dir_all(&dest);
            return Err(err);
        }
    };
    let _ = reveal_folder(&dest, cancel).await;
    Ok(util::outcome(export_toast(written, &dest), true))
}

fn export_toast(count: usize, dest: &Path) -> String {
    let name = display_name(dest);
    if count == 1 {
        format!("Exported 1 page to {name}")
    } else {
        format!("Exported {count} pages to {name}")
    }
}

struct Extraction {
    text: String,
    used_ocr: bool,
}

async fn extract_document(path: &Path, cancel: &CancellationToken) -> anyhow::Result<Extraction> {
    validate_pdf_file(path)?;
    let mut text = String::new();
    let mut page_count = 0u32;
    let mut found = false;

    #[cfg(target_os = "macos")]
    {
        match pdfkit_extract(path, cancel).await {
            Ok((count, value)) if count > 0 || !value.trim().is_empty() => {
                page_count = count;
                text = value;
                found = true;
            }
            Err(err) if is_cancelled(&err) => return Err(err),
            _ => {}
        }
    }

    if !found {
        match external_text(path, cancel).await {
            Ok(Some(value)) => {
                text = value;
                found = true;
            }
            Ok(None) => {}
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(_) => {}
        }
    }

    if page_count == 0 {
        match detect_page_count(path, cancel).await {
            Ok(count) => page_count = count,
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(_) => {}
        }
    }

    if !found && page_count == 0 {
        return Err(missing_tool(text_install_hint()));
    }

    let mut used_ocr = false;
    if needs_ocr(&text, page_count) {
        match ocr_pdf(path, page_count, cancel).await {
            Ok(ocr) if extracted_char_count(&ocr) > 0 => {
                text = ocr;
                used_ocr = true;
            }
            Ok(_) => {}
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(_) => {}
        }
    }

    Ok(Extraction { text, used_ocr })
}

async fn external_text(path: &Path, cancel: &CancellationToken) -> anyhow::Result<Option<String>> {
    if let Some(program) = find_tool("pdftotext") {
        let result = run_argv(&program, &pdftotext_args(path), cancel).await?;
        if result.ok {
            return Ok(Some(result.stdout));
        }
    }
    if let Some(program) = find_tool("mutool") {
        let result = run_argv(&program, &mutool_text_args(path), cancel).await?;
        if result.ok {
            return Ok(Some(result.stdout));
        }
    }
    Ok(None)
}

fn needs_ocr(text: &str, page_count: u32) -> bool {
    page_count >= 1 && extracted_char_count(text) < MIN_EXTRACTED_CHARS
}

fn extracted_char_count(text: &str) -> usize {
    text.chars().filter(|ch| !ch.is_whitespace()).count()
}

async fn ocr_pdf(
    path: &Path,
    page_count: u32,
    cancel: &CancellationToken,
) -> anyhow::Result<String> {
    let limit = page_count.min(MAX_OCR_PAGES);
    if limit == 0 {
        return Ok(String::new());
    }
    let scratch = ScratchDir::create()?;
    let mut blocks = Vec::new();
    for page in 1..=limit {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let png = scratch.path.join(format!("page-{page:03}.png"));
        if rasterize_page(path, page, &png, cancel).await.is_err() {
            continue;
        }
        let recognized = match spark_core::ocr::recognize_text_async(png, cancel.clone()).await {
            Ok(value) => value,
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(_) => continue,
        };
        let recognized = recognized.trim();
        if recognized.is_empty() {
            continue;
        }
        blocks.push(format!("--- Page {page} ---\n{recognized}"));
    }
    Ok(blocks.join("\n\n"))
}

struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn create() -> anyhow::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("spark-pdf-{seq}-{nanos}"));
        fs::create_dir(&path).with_context(|| format!("create {}", path.display()))?;
        Ok(Self { path })
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

async fn merge_pdfs(
    inputs: &[PathBuf],
    output: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    let mergers = available_mergers();
    if mergers.is_empty() {
        return Err(missing_tool(merge_install_hint()));
    }
    let mut failure: Option<anyhow::Error> = None;
    for merger in mergers {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        match dispatch_merge(&merger, inputs, output, cancel).await {
            Ok(()) if has_pdf_header(output) => return Ok(()),
            Ok(()) => {
                discard_output(output, inputs);
                failure = Some(anyhow::anyhow!("merge tool did not write a PDF"));
            }
            Err(err) if is_cancelled(&err) => {
                discard_output(output, inputs);
                return Err(err);
            }
            Err(err) => {
                discard_output(output, inputs);
                failure = Some(err);
            }
        }
    }
    Err(failure.unwrap_or_else(|| missing_tool(merge_install_hint())))
}

enum Merger {
    #[cfg(target_os = "macos")]
    Join(PathBuf),
    #[cfg(target_os = "macos")]
    PdfKit,
    PdfUnite(PathBuf),
    Qpdf(PathBuf),
    Ghostscript(PathBuf),
}

fn available_mergers() -> Vec<Merger> {
    let mut mergers = Vec::new();
    #[cfg(target_os = "macos")]
    {
        if let Some(program) = automator_join() {
            mergers.push(Merger::Join(program));
        }
        if osascript_program().is_some() {
            mergers.push(Merger::PdfKit);
        }
    }
    if let Some(program) = find_tool("pdfunite") {
        mergers.push(Merger::PdfUnite(program));
    }
    if let Some(program) = find_tool("qpdf") {
        mergers.push(Merger::Qpdf(program));
    }
    if let Some(program) = find_tool("gs") {
        mergers.push(Merger::Ghostscript(program));
    }
    mergers
}

async fn dispatch_merge(
    merger: &Merger,
    inputs: &[PathBuf],
    output: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    match merger {
        #[cfg(target_os = "macos")]
        Merger::Join(program) => run_tool(program, &join_args(inputs, output), cancel).await,
        #[cfg(target_os = "macos")]
        Merger::PdfKit => pdfkit_merge(inputs, output, cancel).await,
        Merger::PdfUnite(program) => {
            run_tool(program, &pdfunite_args(inputs, output), cancel).await
        }
        Merger::Qpdf(program) => run_tool(program, &qpdf_args(inputs, output), cancel).await,
        Merger::Ghostscript(program) => {
            if path_has_percent(output) {
                anyhow::bail!("ghostscript cannot use an output path that contains %");
            }
            run_tool(program, &gs_args(inputs, output), cancel).await
        }
    }
}

#[cfg(target_os = "macos")]
fn automator_join() -> Option<PathBuf> {
    let path = PathBuf::from(AUTOMATOR_JOIN);
    util::is_executable(&path).then_some(path)
}

#[cfg(target_os = "macos")]
pub(crate) fn join_args(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut args = vec![arg("--output"), arg(output)];
    args.extend(inputs.iter().map(arg));
    args
}

pub(crate) fn pdfunite_args(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = inputs.iter().map(arg).collect();
    args.push(arg(output));
    args
}

pub(crate) fn qpdf_args(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut args = vec![arg("--empty"), arg("--pages")];
    args.extend(inputs.iter().map(arg));
    args.push(arg("--"));
    args.push(arg(output));
    args
}

pub(crate) fn gs_args(inputs: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut output_arg = OsString::from("-sOutputFile=");
    output_arg.push(output.as_os_str());
    let mut args = vec![
        arg("-dBATCH"),
        arg("-dNOPAUSE"),
        arg("-dSAFER"),
        arg("-q"),
        arg("-sDEVICE=pdfwrite"),
        output_arg,
        arg("--"),
    ];
    args.extend(inputs.iter().map(arg));
    args
}

fn pdftotext_args(path: &Path) -> Vec<OsString> {
    vec![arg(path), arg("-")]
}

fn mutool_text_args(path: &Path) -> Vec<OsString> {
    vec![
        arg("draw"),
        arg("-F"),
        arg("txt"),
        arg("-o"),
        arg("-"),
        arg(path),
    ]
}

fn pdfinfo_args(path: &Path) -> Vec<OsString> {
    vec![arg(path)]
}

fn qpdf_count_args(path: &Path) -> Vec<OsString> {
    vec![arg("--show-npages"), arg(path)]
}

fn mutool_info_args(path: &Path) -> Vec<OsString> {
    vec![arg("info"), arg(path)]
}

#[cfg(target_os = "macos")]
pub(crate) fn osascript_args(script: &str, paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![
        arg("-l"),
        arg("JavaScript"),
        arg("-e"),
        arg(script),
        arg("--"),
    ];
    args.extend(paths.iter().map(arg));
    args
}

#[cfg(target_os = "macos")]
pub(crate) async fn pdfkit_merge(
    inputs: &[PathBuf],
    output: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    let program = osascript_program().ok_or_else(|| missing_tool(merge_install_hint()))?;
    let mut paths: Vec<PathBuf> = inputs.to_vec();
    paths.push(output.to_path_buf());
    let result = run_argv(
        &program,
        &osascript_args(PDFKIT_MERGE_SCRIPT, &paths),
        cancel,
    )
    .await?;
    if result.ok {
        Ok(())
    } else {
        Err(program_failure("osascript", &result))
    }
}

#[cfg(target_os = "macos")]
pub(crate) async fn pdfkit_extract(
    path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<(u32, String)> {
    let program = osascript_program().ok_or_else(|| missing_tool(text_install_hint()))?;
    let result = run_argv(
        &program,
        &osascript_args(PDFKIT_TEXT_SCRIPT, &[path.to_path_buf()]),
        cancel,
    )
    .await?;
    if !result.ok {
        return Err(program_failure("osascript", &result));
    }
    parse_pdfkit_text(&result.stdout)
        .ok_or_else(|| anyhow::anyhow!("PDFKit returned an unreadable result"))
}

#[cfg(target_os = "macos")]
fn parse_pdfkit_text(stdout: &str) -> Option<(u32, String)> {
    let stdout = stdout.strip_suffix('\n').unwrap_or(stdout);
    let (count, text) = stdout.split_once('\n')?;
    let count = count.trim().parse().ok()?;
    Some((count, text.to_owned()))
}

#[cfg(target_os = "macos")]
async fn pdfkit_page_count(path: &Path, cancel: &CancellationToken) -> anyhow::Result<u32> {
    let program = osascript_program().ok_or_else(|| missing_tool(page_count_hint()))?;
    let result = run_argv(
        &program,
        &osascript_args(PDFKIT_COUNT_SCRIPT, &[path.to_path_buf()]),
        cancel,
    )
    .await?;
    if !result.ok {
        return Err(program_failure("osascript", &result));
    }
    result
        .stdout
        .trim()
        .parse()
        .context("PDFKit returned an unreadable page count")
}

async fn detect_page_count(path: &Path, cancel: &CancellationToken) -> anyhow::Result<u32> {
    let mut failure: Option<anyhow::Error> = None;
    #[cfg(target_os = "macos")]
    {
        match pdfkit_page_count(path, cancel).await {
            Ok(count) if count > 0 => return Ok(count),
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(err) => failure = Some(err),
            _ => {}
        }
    }
    for (name, args, bare) in [
        ("pdfinfo", pdfinfo_args(path), false),
        ("qpdf", qpdf_count_args(path), true),
        ("mutool", mutool_info_args(path), false),
    ] {
        match count_with_tool(name, &args, bare, cancel).await {
            Ok(Some(count)) => return Ok(count),
            Ok(None) => {}
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(err) => failure = Some(err),
        }
    }
    if let Some(count) = preview_page_count(path, cancel).await {
        return Ok(count);
    }
    if let Some(err) = failure {
        return Err(err);
    }
    Err(missing_tool(page_count_hint()))
}

async fn count_with_tool(
    name: &str,
    args: &[OsString],
    bare: bool,
    cancel: &CancellationToken,
) -> anyhow::Result<Option<u32>> {
    let Some(program) = find_tool(name) else {
        return Ok(None);
    };
    let result = run_argv(&program, args, cancel).await?;
    if !result.ok {
        return Err(program_failure(name, &result));
    }
    let count = if bare {
        parse_bare_count(&result.stdout)
    } else {
        parse_page_count_line(&result.stdout)
    };
    Ok(count.filter(|value| *value > 0))
}

fn parse_page_count_line(stdout: &str) -> Option<u32> {
    for line in stdout.lines() {
        let line = line.trim();
        let rest = line
            .strip_prefix("Pages:")
            .or_else(|| line.strip_prefix("pages:"))?;
        if let Ok(count) = rest.trim().parse::<u32>() {
            return Some(count);
        }
    }
    None
}

fn parse_bare_count(stdout: &str) -> Option<u32> {
    stdout.trim().parse().ok()
}

async fn preview_page_count(path: &Path, cancel: &CancellationToken) -> Option<u32> {
    let preview =
        spark_core::preview_path_page_async(path.to_path_buf(), 1, cancel.clone()).await?;
    if cancel.is_cancelled() {
        return None;
    }
    (preview.kind == "pdf" && preview.page_count > 0).then_some(preview.page_count)
}

pub(crate) async fn write_page_pngs(
    pdf: &Path,
    pages: &[u32],
    dest_dir: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<usize> {
    for page in pages {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let png = dest_dir.join(format!("page-{page:03}.png"));
        rasterize_page(pdf, *page, &png, cancel).await?;
    }
    Ok(pages.len())
}

async fn rasterize_page(
    pdf: &Path,
    page: u32,
    dest: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    if let Some(preview) =
        spark_core::preview_path_page_async(pdf.to_path_buf(), page, cancel.clone()).await
    {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if preview.kind == "pdf" {
            let image = PathBuf::from(&preview.image_path);
            if is_png(&image) && copy_file(&image, dest).is_ok() && is_png(dest) {
                return Ok(());
            }
        }
    }
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let Some(program) = find_tool("pdftoppm") else {
        return Err(missing_tool(raster_install_hint()));
    };
    rasterize_with_pdftoppm(&program, pdf, page, dest, cancel).await
}

async fn rasterize_with_pdftoppm(
    program: &Path,
    pdf: &Path,
    page: u32,
    dest: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    let prefix = dest.with_extension("");
    let page_no = page.to_string();
    let args = vec![
        arg("-png"),
        arg("-f"),
        arg(&page_no),
        arg("-l"),
        arg(&page_no),
        arg("-singlefile"),
        arg(pdf),
        arg(&prefix),
    ];
    run_tool(program, &args, cancel).await?;
    if is_png(dest) {
        Ok(())
    } else {
        anyhow::bail!("pdftoppm did not write a PNG");
    }
}

async fn reveal_folder(path: &Path, cancel: &CancellationToken) -> anyhow::Result<()> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let result = match util::host_os() {
        util::HostOs::Macos => {
            let program = bundled_executable("open");
            match program {
                Some(program) => run_argv(&program, &[arg("-R"), arg(path)], cancel).await,
                None => return Ok(()),
            }
        }
        util::HostOs::Linux => match find_tool("xdg-open") {
            Some(program) => run_argv(&program, &[arg(path)], cancel).await,
            None => return Ok(()),
        },
        util::HostOs::Windows => run_argv(Path::new("explorer"), &[arg(path)], cancel).await,
    };
    match result {
        Err(err) if is_cancelled(&err) => Err(err),
        _ => Ok(()),
    }
}

fn bundled_executable(name: &str) -> Option<PathBuf> {
    let bundled = PathBuf::from(format!("/usr/bin/{name}"));
    if util::is_executable(&bundled) {
        Some(bundled)
    } else {
        find_tool(name)
    }
}

#[cfg(target_os = "macos")]
fn osascript_program() -> Option<PathBuf> {
    bundled_executable("osascript")
}

fn copy_file(from: &Path, to: &Path) -> anyhow::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(from, to).with_context(|| format!("copy {}", to.display()))?;
    Ok(())
}

fn has_pdf_header(path: &Path) -> bool {
    read_prefix(path, 1_024).is_some_and(|bytes| bytes.windows(5).any(|window| window == b"%PDF-"))
}

fn is_png(path: &Path) -> bool {
    read_prefix(path, 8).is_some_and(|bytes| bytes == b"\x89PNG\r\n\x1a\n")
}

fn read_prefix(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let mut file = fs::File::open(path).ok()?;
    let mut buffer = vec![0_u8; limit];
    let read = Read::read(&mut file, &mut buffer).ok()?;
    buffer.truncate(read);
    Some(buffer)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageRangeError;

pub(crate) fn parse_page_range(spec: &str, total_pages: u32) -> Result<Vec<u32>, PageRangeError> {
    let spec = spec.trim();
    if spec.is_empty() || spec.len() > 4_096 {
        return Err(PageRangeError);
    }
    if spec.eq_ignore_ascii_case("all") {
        if total_pages == 0 {
            return Ok(Vec::new());
        }
        let end = total_pages.min(MAX_EXPORT_PAGES);
        return Ok((1..=end).collect());
    }
    let mut pages = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(PageRangeError);
        }
        if part.contains('-') {
            let Some((start_text, end_text)) = part.split_once('-') else {
                return Err(PageRangeError);
            };
            if start_text.is_empty()
                || end_text.is_empty()
                || part.matches('-').count() != 1
                || !start_text.chars().all(|ch| ch.is_ascii_digit())
                || !end_text.chars().all(|ch| ch.is_ascii_digit())
            {
                return Err(PageRangeError);
            }
            let start = parse_page_number(start_text)?;
            let end = parse_page_number(end_text)?;
            if start > end {
                return Err(PageRangeError);
            }
            let end = end.min(total_pages);
            if start > total_pages || start > end {
                return Err(PageRangeError);
            }
            for page in start..=end {
                if push_page(&mut pages, page) {
                    return Ok(pages);
                }
            }
        } else {
            let page = parse_page_number(part)?;
            if page > total_pages {
                return Err(PageRangeError);
            }
            if push_page(&mut pages, page) {
                return Ok(pages);
            }
        }
    }
    if pages.is_empty() {
        Err(PageRangeError)
    } else {
        Ok(pages)
    }
}

fn parse_page_number(token: &str) -> Result<u32, PageRangeError> {
    if token.is_empty() || !token.chars().all(|ch| ch.is_ascii_digit()) {
        return Err(PageRangeError);
    }
    let value = token.parse::<u32>().map_err(|_| PageRangeError)?;
    if value == 0 {
        Err(PageRangeError)
    } else {
        Ok(value)
    }
}

fn push_page(pages: &mut Vec<u32>, page: u32) -> bool {
    if !pages.contains(&page) {
        pages.push(page);
    }
    pages.len() == MAX_EXPORT_PAGES as usize
}

fn page_spec_from_text(text: &str) -> Result<Option<String>, PageRangeError> {
    let mut specs = Vec::new();
    for token in tokenize(text) {
        let token = token.trim_matches(|ch: char| matches!(ch, ',' | ';' | ':'));
        if token.is_empty() || is_pdf_path(Path::new(token)) || !looks_like_page_spec(token) {
            continue;
        }
        specs.push(token.to_owned());
    }
    if specs.is_empty() {
        return Ok(None);
    }
    let joined = specs.join(",");
    parse_page_range(&joined, u32::MAX)?;
    Ok(Some(joined))
}

fn looks_like_page_spec(token: &str) -> bool {
    if token.eq_ignore_ascii_case("all") {
        return true;
    }
    let mut saw_digit = false;
    for ch in token.chars() {
        if ch.is_ascii_digit() {
            saw_digit = true;
            continue;
        }
        if ch == '-' || ch == ',' {
            continue;
        }
        return false;
    }
    saw_digit
}

pub(crate) fn merged_pdf_path(directory: &Path) -> PathBuf {
    non_clobber_path(directory, "Merged", Some("pdf"))
}

pub(crate) fn pages_dir_path(directory: &Path, stem: &str) -> PathBuf {
    non_clobber_path(directory, &format!("{}_pages", sanitize_stem(stem)), None)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn text_output_path(directory: &Path, stem: &str) -> PathBuf {
    non_clobber_path(directory, &sanitize_stem(stem), Some("txt"))
}

fn non_clobber_path(directory: &Path, stem: &str, extension: Option<&str>) -> PathBuf {
    let mut index = 1u32;
    loop {
        let candidate = indexed_name(directory, stem, extension, index);
        if !path_occupied(&candidate) || index >= 10_000 {
            return candidate;
        }
        index += 1;
    }
}

fn indexed_name(directory: &Path, stem: &str, extension: Option<&str>, index: u32) -> PathBuf {
    let base = if index <= 1 {
        stem.to_owned()
    } else {
        format!("{stem} ({index})")
    };
    match extension {
        Some(extension) => directory.join(format!("{base}.{extension}")),
        None => directory.join(base),
    }
}

fn path_occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn reserve_text_file(directory: &Path, stem: &str) -> anyhow::Result<PathBuf> {
    let stem = sanitize_stem(stem);
    for index in 1..10_000u32 {
        let candidate = indexed_name(directory, &stem, Some("txt"), index);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                drop(file);
                return Ok(candidate);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("create {}", candidate.display()));
            }
        }
    }
    anyhow::bail!("could not choose a free file name")
}

fn reserve_pages_dir(directory: &Path, stem: &str) -> anyhow::Result<PathBuf> {
    let stem = format!("{}_pages", sanitize_stem(stem));
    for index in 1..10_000u32 {
        let candidate = indexed_name(directory, &stem, None, index);
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("create {}", candidate.display()));
            }
        }
    }
    anyhow::bail!("could not choose a free folder name")
}

fn stem_from_path(path: &Path) -> String {
    let raw = path
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "document".to_owned());
    sanitize_stem(&raw)
}

fn sanitize_stem(stem: &str) -> String {
    let mut cleaned = String::new();
    for ch in stem.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    trim_stem_tail(&mut cleaned);
    if cleaned.chars().count() > 80 {
        cleaned = cleaned.chars().take(80).collect();
        trim_stem_tail(&mut cleaned);
    }
    if cleaned.is_empty() {
        "document".to_owned()
    } else {
        cleaned
    }
}

fn trim_stem_tail(value: &mut String) {
    while value.ends_with(' ') || value.ends_with('.') {
        value.pop();
    }
}

fn explicit_pdf_tokens(query: &str) -> Vec<String> {
    tokenize(query)
        .into_iter()
        .map(|token| {
            token
                .trim_matches(|ch: char| matches!(ch, ',' | ';' | ':'))
                .to_owned()
        })
        .filter(|token| is_pdf_path(Path::new(token)))
        .collect()
}

fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(active) if ch == active => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn resolve_path(token: &str, active_dir: Option<&Path>) -> PathBuf {
    let expanded = expand_user(Path::new(token));
    if expanded.is_absolute() {
        return expanded;
    }
    if let Some(dir) = active_dir.filter(|dir| dir.is_dir()) {
        return dir.join(expanded);
    }
    expanded
}

fn expand_user(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let Some(rest) = text.strip_prefix('~') else {
        return path.to_path_buf();
    };
    if !(rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\')) {
        return path.to_path_buf();
    }
    let Some(home) = dirs::home_dir() else {
        return path.to_path_buf();
    };
    if rest.is_empty() {
        home
    } else {
        home.join(rest.trim_start_matches(['/', '\\']))
    }
}

fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

fn path_has_percent(path: &Path) -> bool {
    path.as_os_str().to_string_lossy().contains('%')
}

fn arg(value: impl AsRef<OsStr>) -> OsString {
    value.as_ref().to_os_string()
}

fn discard_output(path: &Path, inputs: &[PathBuf]) {
    if inputs.iter().any(|input| input == path) {
        return;
    }
    let _ = fs::remove_file(path);
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let absolute = [
        PathBuf::from(format!("/usr/bin/{name}")),
        PathBuf::from(format!("/opt/homebrew/bin/{name}")),
        PathBuf::from(format!("/usr/local/bin/{name}")),
    ];
    util::find_executable(&[name], &[], &absolute)
}

struct ProgramOutput {
    ok: bool,
    stdout: String,
    stderr: String,
}

async fn run_tool(
    program: &Path,
    args: &[OsString],
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    let result = run_argv(program, args, cancel).await?;
    if result.ok {
        Ok(())
    } else {
        Err(program_failure(&program_name(program), &result))
    }
}

async fn run_argv(
    program: &Path,
    args: &[OsString],
    cancel: &CancellationToken,
) -> anyhow::Result<ProgramOutput> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .env_remove("GS_OPTIONS");
    let child = command
        .spawn()
        .with_context(|| format!("failed to run {}", program_name(program)))?;
    let mut wait = std::pin::pin!(child.wait_with_output());
    let mut timeout = std::pin::pin!(tokio::time::sleep(TOOL_TIMEOUT));
    let finished = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            anyhow::bail!("cancelled");
        }
        () = &mut timeout => {
            anyhow::bail!("{} timed out", program_name(program));
        }
        result = &mut wait => result,
    };
    let output = finished.with_context(|| format!("{} failed", program_name(program)))?;
    Ok(ProgramOutput {
        ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn program_name(program: &Path) -> String {
    program
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| program.display().to_string())
}

fn program_failure(program: &str, output: &ProgramOutput) -> anyhow::Error {
    let detail = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    if detail.is_empty() {
        anyhow::anyhow!("{program} failed")
    } else {
        anyhow::anyhow!("{program} failed: {}", util::truncate_chars(detail, 180))
    }
}

fn missing_tool(message: impl AsRef<str>) -> anyhow::Error {
    anyhow::anyhow!("{TOOL_HINT_PREFIX}{}", message.as_ref())
}

fn tool_hint(err: &anyhow::Error) -> Option<String> {
    err.chain().find_map(|cause| {
        cause
            .to_string()
            .strip_prefix(TOOL_HINT_PREFIX)
            .map(str::to_owned)
    })
}

fn is_cancelled(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| cause.to_string() == "cancelled")
}

pub(crate) fn merge_install_hint() -> String {
    match util::host_os() {
        util::HostOs::Macos => "No PDF merge tool found. Install poppler (`brew install poppler`) for pdfunite, or qpdf (`brew install qpdf`).".to_owned(),
        util::HostOs::Linux => "No PDF merge tool found. Install poppler-utils (`sudo apt install poppler-utils`) or qpdf (`sudo apt install qpdf`).".to_owned(),
        util::HostOs::Windows => "No PDF merge tool found. Install qpdf or Poppler for Windows and add qpdf or pdfunite to PATH.".to_owned(),
    }
}

fn text_install_hint() -> String {
    match util::host_os() {
        util::HostOs::Macos => "Could not extract PDF text. Install poppler (`brew install poppler`) so pdftotext is on PATH.".to_owned(),
        util::HostOs::Linux => "Could not extract PDF text. Install poppler-utils (`sudo apt install poppler-utils`) or mupdf-tools (`sudo apt install mupdf-tools`).".to_owned(),
        util::HostOs::Windows => "Could not extract PDF text. Install Poppler for Windows (pdftotext) or MuPDF (mutool) and add it to PATH.".to_owned(),
    }
}

fn raster_install_hint() -> String {
    match util::host_os() {
        util::HostOs::Macos => "Could not render PDF pages. Install poppler (`brew install poppler`) so pdftoppm is on PATH.".to_owned(),
        util::HostOs::Linux => "Could not render PDF pages. Install poppler-utils (`sudo apt install poppler-utils`).".to_owned(),
        util::HostOs::Windows => "Could not render PDF pages. Install Poppler for Windows and add pdftoppm to PATH.".to_owned(),
    }
}

fn page_count_hint() -> String {
    match util::host_os() {
        util::HostOs::Macos => "Could not read the PDF page count.".to_owned(),
        util::HostOs::Linux => "Could not read the PDF page count. Install poppler-utils (`sudo apt install poppler-utils`) or qpdf.".to_owned(),
        util::HostOs::Windows => "Could not read the PDF page count. Install qpdf or Poppler (pdfinfo) and add it to PATH.".to_owned(),
    }
}

fn encode(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "{}".to_owned())
}

fn decode<T: DeserializeOwned>(payload: &str) -> anyhow::Result<T> {
    serde_json::from_str(payload).context("pdf action payload is invalid")
}

#[cfg(test)]
mod tests {
    use super::*;
    use spark_core::ItemAction;

    fn ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: match trigger {
                Some(trigger) if terms.is_empty() => trigger.to_owned(),
                Some(trigger) => format!("{trigger} {terms}"),
                None => terms.to_owned(),
            },
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 20,
        }
    }

    fn titles(items: &[SearchItem]) -> Vec<&str> {
        items.iter().map(|item| item.title.as_str()).collect()
    }

    fn plugin_action(item: &SearchItem) -> (&str, &str) {
        match &item.primary_action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                assert_eq!(plugin_id, "pdf-tools");
                (action_id, payload)
            }
            other => panic!("unexpected action {other:?}"),
        }
    }

    #[cfg(target_os = "macos")]
    fn pdf_escape(text: &str) -> String {
        let mut escaped = String::new();
        for ch in text.chars() {
            match ch {
                '\\' | '(' | ')' => {
                    escaped.push('\\');
                    escaped.push(ch);
                }
                ch if (' '..='~').contains(&ch) => escaped.push(ch),
                _ => escaped.push('?'),
            }
        }
        escaped
    }

    #[cfg(target_os = "macos")]
    fn single_page_pdf(text: &str) -> Vec<u8> {
        let content = format!("BT /F1 24 Tf 72 72 Td ({}) Tj ET", pdf_escape(text));
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_owned(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        ];
        let mut body = Vec::from(b"%PDF-1.4\n".as_slice());
        let mut offsets = Vec::with_capacity(objects.len());
        for (index, object) in objects.iter().enumerate() {
            offsets.push(body.len());
            body.extend(format!("{} 0 obj\n", index + 1).as_bytes());
            body.extend(object.as_bytes());
            body.extend(b"\nendobj\n");
        }
        let xref_at = body.len();
        body.extend(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        body.extend(b"0000000000 65535 f \n");
        for offset in offsets {
            body.extend(format!("{offset:010} 00000 n \n").as_bytes());
        }
        body.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        body
    }

    #[test]
    fn metadata_describes_the_pdf_toolkit() {
        let plugin = PdfToolsPlugin::new();
        let meta = BuiltinPlugin::meta(&plugin);
        assert_eq!(meta.id, "pdf-tools");
        assert_eq!(meta.name, "PDF Toolkit");
        assert_eq!(
            meta.description,
            "Merge PDFs, extract text with OCR fallback, and export PDF pages to PNG"
        );
        assert_eq!(meta.trigger, "pdf");
        assert_eq!(meta.icon_key, "file");
        assert_eq!(meta.accent_hex, "#EF4444");
        assert_eq!(meta.category, "Files");
        assert_eq!(
            meta.placeholder,
            "Merge selected PDFs, extract text/OCR, or export pages as PNG"
        );
        assert_eq!(meta.debounce_ms, 20);
        assert_eq!(MAX_PDF_INPUT_BYTES, 256 * 1024 * 1024);
        assert_eq!(MAX_EXPORT_PAGES, 100);
        assert_eq!(MAX_MERGE_FILES, 64);
    }

    #[test]
    fn page_range_parses_all_single_span_and_list() {
        assert_eq!(parse_page_range("all", 3).unwrap(), vec![1, 2, 3]);
        assert_eq!(parse_page_range(" All ", 2).unwrap(), vec![1, 2]);
        assert_eq!(parse_page_range("1", 4).unwrap(), vec![1]);
        assert_eq!(parse_page_range("2-5", 10).unwrap(), vec![2, 3, 4, 5]);
        assert_eq!(parse_page_range("1,3-4", 10).unwrap(), vec![1, 3, 4]);
        assert_eq!(parse_page_range("1, 3-4", 10).unwrap(), vec![1, 3, 4]);
        assert_eq!(parse_page_range("2-5", 4).unwrap(), vec![2, 3, 4]);
        assert_eq!(parse_page_range("1,1,2-3", 5).unwrap(), vec![1, 2, 3]);
    }

    #[test]
    fn page_range_rejects_invalid_reversed_and_zero() {
        for spec in [
            "", "0", "0-2", "5-2", "2-1", "1-", "-3", "foo", "1,,2", "1-2-3", "00",
        ] {
            assert!(parse_page_range(spec, 10).is_err(), "{spec}");
        }
        assert!(parse_page_range("4", 3).is_err());
        assert!(parse_page_range("4-5", 3).is_err());
        assert!(page_spec_from_text("pdf png 5-2").is_err());
        assert_eq!(
            page_spec_from_text("pdf png 1,3-4").unwrap().as_deref(),
            Some("1,3-4")
        );
        assert_eq!(page_spec_from_text("提取文字").unwrap(), None);
    }

    #[test]
    fn page_range_clamps_to_max_export_pages() {
        let ranged = parse_page_range("1-500", 500).unwrap();
        assert_eq!(ranged.len(), MAX_EXPORT_PAGES as usize);
        assert_eq!(ranged.first().copied(), Some(1));
        assert_eq!(ranged.last().copied(), Some(MAX_EXPORT_PAGES));
        let all = parse_page_range("all", 250).unwrap();
        assert_eq!(all.len(), MAX_EXPORT_PAGES as usize);
        assert_eq!(all.first().copied(), Some(1));
        assert_eq!(all.last().copied(), Some(MAX_EXPORT_PAGES));
        assert_eq!(parse_page_range("all", 0).unwrap(), Vec::<u32>::new());
    }

    #[test]
    fn output_names_do_not_clobber() {
        let dir = tempfile::tempdir().unwrap();
        let first = merged_pdf_path(dir.path());
        assert_eq!(first, dir.path().join("Merged.pdf"));
        fs::write(&first, b"keep").unwrap();
        let second = merged_pdf_path(dir.path());
        assert_eq!(second.file_name().unwrap(), "Merged (2).pdf");
        fs::write(&second, b"keep").unwrap();
        assert_eq!(fs::read(&first).unwrap(), b"keep");

        let folder = pages_dir_path(dir.path(), "report");
        assert_eq!(folder.file_name().unwrap(), "report_pages");
        fs::create_dir(&folder).unwrap();
        let next_folder = pages_dir_path(dir.path(), "report");
        assert_eq!(next_folder.file_name().unwrap(), "report_pages (2)");

        let text = text_output_path(dir.path(), "report");
        assert_eq!(text.file_name().unwrap(), "report.txt");
        fs::write(&text, b"keep").unwrap();
        assert_eq!(
            text_output_path(dir.path(), "report").file_name().unwrap(),
            "report (2).txt"
        );
        assert_eq!(fs::read(&text).unwrap(), b"keep");
    }

    #[test]
    fn global_query_requires_a_pdf_and_a_keyword() {
        let plugin = PdfToolsPlugin::new();
        let cloned = plugin.clone();
        assert!(!plugin.matches_global_query(""));
        assert!(!plugin.matches_global_query("合并"));
        assert!(!plugin.matches_global_query("pdf text"));
        assert!(!plugin.matches_global_query("hello pdf"));
        assert!(plugin.matches_global_query("合并 /tmp/a.pdf"));
        assert!(plugin.matches_global_query("PDF Text /tmp/a.PDF"));
        assert!(plugin.matches_global_query("split pdf \"/tmp/my file.pdf\""));
        assert!(!plugin.matches_global_query("split pdf \"/tmp/my file.txt\""));
        cloned.set_active_context(None, vec![PathBuf::from("/tmp/notes.PDF")]);
        for keyword in [
            "merge pdf",
            "合并pdf",
            "合并",
            "pdf text",
            "提取文字",
            "pdf ocr",
            "pdf png",
            "pdf转图",
            "导出图片",
            "split pdf",
            "拆分pdf",
        ] {
            assert!(plugin.matches_global_query(keyword), "{keyword}");
        }
        assert!(!plugin.matches_global_query("open safari"));
        cloned.set_active_context(None, vec![PathBuf::from("/tmp/notes.txt")]);
        assert!(!plugin.matches_global_query("合并"));
        assert!(plugin.matches_global_query("导出图片 ~/Docs/a.pdf"));
    }

    #[tokio::test]
    async fn query_items_follow_selection_size() {
        let cancel = CancellationToken::new();
        let dir = tempfile::tempdir().unwrap();
        let plugin = PdfToolsPlugin::new();
        let none = plugin.run_query(&ctx(Some("pdf"), ""), &cancel).await;
        assert_eq!(titles(&none), vec!["Select PDF files"]);
        assert!(
            plugin
                .run_query(&ctx(None, "hello"), &cancel)
                .await
                .is_empty()
        );
        assert!(
            plugin
                .run_query(&ctx(Some("hash"), "pdf"), &cancel)
                .await
                .is_empty()
        );

        let report = dir.path().join("report.pdf");
        fs::write(&report, b"%PDF-1.4\n").unwrap();
        plugin.set_active_context(Some(dir.path().to_path_buf()), vec![report.clone()]);
        let single = plugin.run_query(&ctx(Some("pdf"), "1-3"), &cancel).await;
        assert_eq!(
            titles(&single),
            vec!["Extract Text from report.pdf", "Export Pages as PNG"]
        );
        let extract = &single[0];
        assert_eq!(
            extract.secondary_actions[0].label,
            "Save Extracted Text (.txt)"
        );
        let (action, payload) = plugin_action(extract);
        assert_eq!(action, "extract");
        let (save_action, save_payload) = match &extract.secondary_actions[0].action {
            ItemAction::ExecutePlugin {
                action_id, payload, ..
            } => (action_id.as_str(), payload.as_str()),
            other => panic!("unexpected save action {other:?}"),
        };
        assert_eq!(save_action, "save-text");
        assert_eq!(save_payload, payload);
        let export = &single[1];
        let (action, payload) = plugin_action(export);
        assert_eq!(action, "export-png");
        let body: serde_json::Value = serde_json::from_str(payload).unwrap();
        assert_eq!(body["pages"], "1-3");
        assert!(body["input"].as_str().unwrap().ends_with("report.pdf"));

        let invalid = plugin.run_query(&ctx(Some("pdf"), "5-2"), &cancel).await;
        assert_eq!(
            titles(&invalid),
            vec!["Extract Text from report.pdf", "Invalid page range"]
        );

        let notes = dir.path().join("notes.pdf");
        fs::write(&notes, b"%PDF-1.4\n").unwrap();
        let other = dir.path().join("notes.txt");
        fs::write(&other, b"hi").unwrap();
        plugin.set_active_context(
            Some(dir.path().to_path_buf()),
            vec![report.clone(), notes, other],
        );
        let merged = plugin.run_query(&ctx(None, "合并pdf"), &cancel).await;
        assert_eq!(titles(&merged), vec!["Merge 2 PDFs"]);
        let (action, payload) = plugin_action(&merged[0]);
        assert_eq!(action, "merge");
        let body: serde_json::Value = serde_json::from_str(payload).unwrap();
        assert_eq!(body["inputs"].as_array().unwrap().len(), 2);

        plugin.set_active_context(Some(dir.path().to_path_buf()), Vec::new());
        assert!(plugin.matches_global_query("pdf text report.pdf"));
        let from_path = plugin
            .run_query(&ctx(None, "pdf text report.pdf"), &cancel)
            .await;
        assert!(
            titles(&from_path)
                .iter()
                .any(|title| title.contains("Extract Text"))
        );
        plugin.set_active_context(None, Vec::new());
        assert!(
            plugin
                .run_query(&ctx(None, "合并pdf"), &cancel)
                .await
                .is_empty()
        );
    }

    #[test]
    fn merge_and_render_commands_keep_paths_in_argv() {
        let inputs = vec![PathBuf::from("/tmp/a;rm.pdf"), PathBuf::from("/tmp/b.pdf")];
        let output = PathBuf::from("/tmp/Merged (2).pdf");
        let unite = pdfunite_args(&inputs, &output);
        assert_eq!(unite.last().unwrap(), &arg(&output));
        assert!(unite.iter().any(|value| value == &arg("/tmp/a;rm.pdf")));
        let qpdf = qpdf_args(&inputs, &output);
        assert_eq!(&qpdf[..2], &[arg("--empty"), arg("--pages")]);
        assert_eq!(qpdf[qpdf.len() - 2], arg("--"));
        assert_eq!(qpdf.last().unwrap(), &arg(&output));
        let gs = gs_args(&inputs, &output);
        assert!(gs.iter().any(|value| value == &arg("-dBATCH")));
        assert!(gs.iter().any(|value| value == &arg("-dNOPAUSE")));
        assert!(gs.iter().any(|value| value == &arg("-q")));
        assert!(gs.iter().any(|value| value == &arg("-sDEVICE=pdfwrite")));
        assert!(
            gs.iter()
                .any(|value| { value.to_string_lossy() == "-sOutputFile=/tmp/Merged (2).pdf" })
        );
        assert!(!gs.iter().any(|value| {
            let text = value.to_string_lossy();
            text.contains("sh -c") || text == "bash"
        }));
        let hint = tool_hint(&missing_tool(merge_install_hint())).expect("hint");
        assert!(!hint.starts_with("tool-missing"));
        assert!(hint.contains("poppler") || hint.contains("qpdf"));
        assert!(!hint.contains("sh -c"));
        #[cfg(target_os = "macos")]
        {
            let joined = join_args(&inputs, &output);
            assert_eq!(joined[0], arg("--output"));
            assert_eq!(joined[1], arg(&output));
            let script_args = osascript_args(PDFKIT_TEXT_SCRIPT, &[PathBuf::from("/tmp/a;rm.pdf")]);
            assert_eq!(
                &script_args[..5],
                &[
                    arg("-l"),
                    arg("JavaScript"),
                    arg("-e"),
                    arg(PDFKIT_TEXT_SCRIPT),
                    arg("--")
                ]
            );
            assert_eq!(script_args[5], arg("/tmp/a;rm.pdf"));
            assert!(PDFKIT_MERGE_SCRIPT.contains("function run(argv)"));
            assert!(PDFKIT_MERGE_SCRIPT.contains("PDFKit"));
            assert!(!PDFKIT_MERGE_SCRIPT.contains("/tmp/a"));
            assert!(!PDFKIT_TEXT_SCRIPT.contains("sh -c"));
        }
    }

    #[tokio::test]
    async fn oversized_pdf_is_refused_without_reading_it_all() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("huge.pdf");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_PDF_INPUT_BYTES + 1).unwrap();
        drop(file);
        let plugin = PdfToolsPlugin::new();
        plugin.set_active_context(Some(dir.path().to_path_buf()), vec![path]);
        let items = plugin
            .run_query(&ctx(Some("pdf"), ""), &CancellationToken::new())
            .await;
        assert_eq!(titles(&items), vec!["PDF is too large"]);
        assert!(items[0].subtitle.contains("256 MiB"));
    }

    #[tokio::test]
    async fn hint_action_stays_open() {
        let plugin = PdfToolsPlugin::new();
        let outcome = plugin
            .run_execute("hint", "", &CancellationToken::new())
            .await
            .unwrap();
        assert!(!outcome.close_launcher);
        assert!(outcome.toast.unwrap().contains("PDF"));
        let error = plugin
            .run_execute(
                "merge",
                &serde_json::json!({
                    "inputs": ["/definitely/missing-a.pdf", "/definitely/missing-b.pdf"],
                    "directory": "/tmp"
                })
                .to_string(),
                &CancellationToken::new(),
            )
            .await
            .unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("Cannot read")
                || message.contains("not a PDF")
                || message.contains("No such")
        );
        assert!(!message.contains("sh -c"));
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_pdfkit_merges_and_extracts_text() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("pwned-marker");
        let weird = dir
            .path()
            .join(format!("notes; touch {}", marker.display()));
        fs::create_dir_all(&weird).unwrap();
        let sentence = "Hello from the Spark PDF toolkit text";
        let beta_sentence = "Beta page from Spark PDF toolkit";
        assert!(extracted_char_count(sentence) >= MIN_EXTRACTED_CHARS);
        assert!(extracted_char_count(beta_sentence) >= MIN_EXTRACTED_CHARS);
        let alpha = weird.join("Alpha (1).pdf");
        let beta = weird.join("Beta.pdf");
        let alpha_bytes = single_page_pdf(sentence);
        let beta_bytes = single_page_pdf(beta_sentence);
        fs::write(&alpha, &alpha_bytes).unwrap();
        fs::write(&beta, &beta_bytes).unwrap();

        let cancel = CancellationToken::new();
        let merged = weird.join("kit-merged.pdf");
        pdfkit_merge(&[alpha.clone(), beta.clone()], &merged, &cancel)
            .await
            .unwrap();
        let merged_bytes = fs::read(&merged).unwrap();
        assert!(merged_bytes.windows(5).any(|window| window == b"%PDF-"));
        let (count, text) = pdfkit_extract(&merged, &cancel).await.unwrap();
        assert_eq!(count, 2, "{text}");
        assert!(text.contains(sentence), "{text}");
        assert!(text.contains("Beta page"), "{text}");
        assert_eq!(fs::read(&alpha).unwrap(), alpha_bytes);
        assert!(!marker.exists());

        let (count, text) = pdfkit_extract(&alpha, &cancel).await.unwrap();
        assert_eq!(count, 1);
        assert!(text.contains(sentence), "{text}");

        let plugin = PdfToolsPlugin::new();
        plugin.set_active_context(Some(weird.clone()), vec![alpha.clone(), beta.clone()]);
        let items = plugin.run_query(&ctx(Some("pdf"), ""), &cancel).await;
        assert_eq!(titles(&items), vec!["Merge 2 PDFs"]);
        let (action, payload) = plugin_action(&items[0]);
        let outcome = plugin.run_execute(action, payload, &cancel).await.unwrap();
        let toast = outcome.toast.unwrap();
        assert!(toast.contains("Merged"), "{toast}");
        let produced = weird.join("Merged.pdf");
        assert!(produced.is_file(), "{toast}");
        let (count, _) = pdfkit_extract(&produced, &cancel).await.unwrap();
        assert_eq!(count, 2);
        assert!(!marker.exists());
        assert_eq!(fs::read(&alpha).unwrap(), alpha_bytes);

        plugin.set_active_context(Some(weird.clone()), vec![alpha.clone()]);
        let items = plugin.run_query(&ctx(Some("pdf"), ""), &cancel).await;
        let extract = items
            .iter()
            .find(|item| item.title.contains("Extract"))
            .unwrap();
        let (action, payload) = plugin_action(extract);
        let outcome = plugin.run_execute(action, payload, &cancel).await.unwrap();
        let copied = outcome.copy_text.expect("clipboard text");
        assert!(copied.contains(sentence), "{copied}");
        assert!(!copied.contains("tool-missing"));

        let ItemAction::ExecutePlugin {
            action_id, payload, ..
        } = &extract.secondary_actions[0].action
        else {
            panic!("save action missing");
        };
        let outcome = plugin
            .run_execute(action_id, payload, &cancel)
            .await
            .unwrap();
        let saved = weird.join("Alpha (1).txt");
        let body = fs::read_to_string(&saved).unwrap();
        assert!(body.contains(sentence), "{body}");
        assert!(outcome.toast.unwrap().contains("Alpha (1).txt"));
        assert!(!marker.exists());
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn macos_exports_one_png_without_opening_finder() {
        let dir = tempfile::tempdir().unwrap();
        let pdf = dir.path().join("report.pdf");
        fs::write(
            &pdf,
            single_page_pdf("Hello from the Spark PDF toolkit text"),
        )
        .unwrap();
        let dest = dir.path().join("report_pages");
        fs::create_dir(&dest).unwrap();
        let count = write_page_pngs(&pdf, &[1], &dest, &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(count, 1);
        let png = fs::read(dest.join("page-001.png")).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}
