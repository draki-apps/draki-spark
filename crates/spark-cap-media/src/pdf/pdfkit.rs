//! PDFKit through `osascript -l JavaScript`. Paths are argv, never script text.

use std::path::{Path, PathBuf};

use anyhow::Context;
use tokio_util::sync::CancellationToken;

use super::args::osascript_args;
use super::process::merge_install_hint;
use super::process::page_count_hint;
use super::process::{
    bundled_executable, missing_tool, program_failure, run_argv, text_install_hint,
};

const MERGE_SCRIPT: &str = r#"function run(argv) {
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

const TEXT_SCRIPT: &str = r#"function run(argv) {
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

const COUNT_SCRIPT: &str = r#"function run(argv) {
  ObjC.import("PDFKit");
  var doc = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0]));
  if (!doc || (doc.isNil && doc.isNil())) {
    throw new Error("open failed");
  }
  return String(Number(doc.pageCount));
}
"#;

pub(crate) fn osascript_program() -> Option<PathBuf> {
    bundled_executable("osascript")
}

pub(crate) async fn pdfkit_merge(
    inputs: &[PathBuf],
    output: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    let program = osascript_program().ok_or_else(|| missing_tool(merge_install_hint()))?;
    let mut paths = inputs.to_vec();
    paths.push(output.to_path_buf());
    let result = run_argv(&program, &osascript_args(MERGE_SCRIPT, &paths), cancel).await?;
    if result.ok {
        Ok(())
    } else {
        Err(program_failure("osascript", &result))
    }
}

pub(crate) async fn pdfkit_extract(
    path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<(u32, String)> {
    let program = osascript_program().ok_or_else(|| missing_tool(text_install_hint()))?;
    let result = run_argv(
        &program,
        &osascript_args(TEXT_SCRIPT, &[path.to_path_buf()]),
        cancel,
    )
    .await?;
    if !result.ok {
        return Err(program_failure("osascript", &result));
    }
    parse_pdfkit_text(&result.stdout).context("PDFKit returned an unreadable result")
}

pub(crate) async fn pdfkit_page_count(
    path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<u32> {
    let program = osascript_program().ok_or_else(|| missing_tool(page_count_hint()))?;
    let result = run_argv(
        &program,
        &osascript_args(COUNT_SCRIPT, &[path.to_path_buf()]),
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

fn parse_pdfkit_text(stdout: &str) -> Option<(u32, String)> {
    let stdout = stdout.strip_suffix('\n').unwrap_or(stdout);
    let (count, text) = stdout.split_once('\n')?;
    let count = count.trim().parse().ok()?;
    Some((count, text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_do_not_embed_callers_paths() {
        assert!(!MERGE_SCRIPT.contains("/tmp"));
        assert!(MERGE_SCRIPT.contains("argv[0]"));
        assert_eq!(
            parse_pdfkit_text("2\nHello").unwrap(),
            (2, "Hello".to_owned())
        );
        assert!(parse_pdfkit_text("nope").is_none());
    }
}
