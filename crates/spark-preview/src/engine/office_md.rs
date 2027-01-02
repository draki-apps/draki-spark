use std::path::Path;

use super::*;

pub(super) fn docx_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let bytes = read_named_record(path, records, "word/document.xml", budget)?;
    let xml = xml_lossy(&bytes);
    let mut blocks = Vec::new();
    let mut accumulated = 0usize;
    for (_local, inner) in element_inners(&xml, &["p"]) {
        let text = element_text(inner);
        if !text.is_empty() {
            accumulated = accumulated.saturating_add(text.len() + 2);
            blocks.push(text);
            if accumulated > MAX_OFFICE_MARKDOWN + 64 {
                break;
            }
        }
    }
    if blocks.is_empty() {
        let text = element_text(&xml);
        if text.is_empty() {
            return Err(OfficeFault::Invalid);
        }
        return Ok(text);
    }
    Ok(blocks.join("\n\n"))
}

pub(super) fn odt_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let bytes = read_named_record(path, records, "content.xml", budget)?;
    let xml = xml_lossy(&bytes);
    let mut blocks = Vec::new();
    let mut accumulated = 0usize;
    for (local, inner) in element_inners(&xml, &["p", "h"]) {
        let text = element_text(inner);
        if text.is_empty() {
            continue;
        }
        let formatted = if local == "h" {
            format!("## {text}")
        } else {
            text
        };
        accumulated = accumulated.saturating_add(formatted.len() + 2);
        blocks.push(formatted);
        if accumulated > MAX_OFFICE_MARKDOWN + 64 {
            break;
        }
    }
    if blocks.is_empty() {
        Err(OfficeFault::Invalid)
    } else {
        Ok(blocks.join("\n\n"))
    }
}

pub(super) fn pptx_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let mut slides = Vec::new();
    for record in records {
        if let Some(number) = slide_number(&record.name) {
            slides.push((number, record));
        }
    }
    slides.sort_by_key(|item| item.0);
    slides.dedup_by_key(|item| item.0);
    if slides.is_empty() {
        return Err(OfficeFault::Invalid);
    }
    let mut out = String::new();
    for (number, record) in slides {
        let bytes = read_zip_record(path, record, budget)?;
        let xml = xml_lossy(&bytes);
        let mut lines = Vec::new();
        for (_local, inner) in element_inners(&xml, &["p"]) {
            let text = element_text(inner);
            if !text.is_empty() {
                lines.push(text);
            }
        }
        if lines.is_empty() {
            let text = element_text(&xml);
            if !text.is_empty() {
                lines.push(text);
            }
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&format!("## Slide {number}"));
        if !lines.is_empty() {
            out.push_str("\n\n");
            out.push_str(&lines.join("\n"));
        }
        if out.len() > MAX_OFFICE_MARKDOWN {
            break;
        }
    }
    Ok(out)
}

pub(super) fn slide_number(name: &str) -> Option<u32> {
    let name = zip_name_key(name);
    let file = name
        .strip_prefix("ppt/slides/slide")?
        .strip_suffix(".xml")?;
    if file.contains('/') {
        return None;
    }
    let number = file.parse().ok()?;
    (1..=10).contains(&number).then_some(number)
}

pub(super) fn xlsx_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let bytes = read_named_record(path, records, "xl/sharedStrings.xml", budget)?;
    let xml = xml_lossy(&bytes);
    let mut lines = Vec::new();
    for (_local, inner) in element_inners(&xml, &["si"]) {
        if lines.len() >= 80 {
            break;
        }
        let text = element_text(inner);
        if !text.is_empty() {
            lines.push(format!("- {text}"));
        }
    }
    if lines.is_empty() {
        Err(OfficeFault::Invalid)
    } else {
        Ok(lines.join("\n"))
    }
}

pub(super) fn epub_markdown(
    path: &Path,
    records: &[ZipRecord],
    budget: &mut u64,
) -> Result<String, OfficeFault> {
    let mut chosen = Vec::new();
    for record in records {
        let name = zip_name_key(&record.name).to_ascii_lowercase();
        if name.starts_with("meta-inf/") {
            continue;
        }
        if name.ends_with(".xhtml") || name.ends_with(".html") || name.ends_with(".htm") {
            chosen.push(record);
        }
        if chosen.len() == 4 {
            break;
        }
    }
    if chosen.is_empty() {
        return Err(OfficeFault::Invalid);
    }
    let mut blocks = Vec::new();
    let mut accumulated = 0usize;
    for record in chosen {
        let bytes = read_zip_record(path, record, budget)?;
        let xml = xml_lossy(&bytes);
        let mut paragraphs = Vec::new();
        for (local, inner) in element_inners(&xml, &["h1", "h2", "h3", "h4", "h5", "h6", "h", "p"])
        {
            let text = collapse_whitespace(&element_text(inner));
            if text.is_empty() {
                continue;
            }
            if local.starts_with('h') {
                paragraphs.push(format!("## {text}"));
            } else {
                paragraphs.push(text);
            }
        }
        if paragraphs.is_empty() {
            let text = collapse_whitespace(&element_text(&xml));
            if !text.is_empty() {
                paragraphs.push(text);
            }
        }
        if !paragraphs.is_empty() {
            let joined = paragraphs.join("\n\n");
            accumulated = accumulated.saturating_add(joined.len() + 2);
            blocks.push(joined);
        }
        if accumulated > MAX_OFFICE_MARKDOWN + 64 {
            break;
        }
    }
    if blocks.is_empty() {
        Err(OfficeFault::Invalid)
    } else {
        Ok(blocks.join("\n\n"))
    }
}
