//! Page-range parsing (`1-3,5`) with an export cap.

pub const MAX_EXPORT_PAGES: u32 = 100;
pub const MAX_PDF_INPUT_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_MERGE_FILES: usize = 64;

#[derive(Debug, PartialEq, Eq)]
pub struct PageRangeError;

pub fn parse_page_range(spec: &str, total_pages: u32) -> Result<Vec<u32>, PageRangeError> {
    let spec = spec.trim();
    if spec.eq_ignore_ascii_case("all") {
        let end = total_pages.min(MAX_EXPORT_PAGES);
        return Ok((1..=end).collect());
    }
    let mut pages = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(PageRangeError);
        }
        if let Some((start_text, end_text)) = part.split_once('-') {
            if start_text.is_empty()
                || end_text.is_empty()
                || part.matches('-').count() != 1
                || !digits(start_text)
                || !digits(end_text)
            {
                return Err(PageRangeError);
            }
            let start = page_number(start_text)?;
            let end = page_number(end_text)?;
            if start > end || start > total_pages {
                return Err(PageRangeError);
            }
            for page in start..=end.min(total_pages) {
                if push(&mut pages, page) {
                    return Ok(pages);
                }
            }
        } else {
            let page = page_number(part)?;
            if page > total_pages {
                return Err(PageRangeError);
            }
            if push(&mut pages, page) {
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

fn digits(token: &str) -> bool {
    !token.is_empty() && token.chars().all(|ch| ch.is_ascii_digit())
}

fn page_number(token: &str) -> Result<u32, PageRangeError> {
    let value = token.parse::<u32>().map_err(|_| PageRangeError)?;
    if value == 0 {
        Err(PageRangeError)
    } else {
        Ok(value)
    }
}

fn push(pages: &mut Vec<u32>, page: u32) -> bool {
    if !pages.contains(&page) {
        pages.push(page);
    }
    pages.len() == MAX_EXPORT_PAGES as usize
}

pub fn page_spec_from_text(text: &str) -> Result<Option<String>, PageRangeError> {
    let mut specs = Vec::new();
    for token in text.split_whitespace() {
        let token = token.trim_matches(|ch: char| matches!(ch, ',' | ';' | ':'));
        if token.is_empty() || token.to_ascii_lowercase().ends_with(".pdf") {
            continue;
        }
        if token.eq_ignore_ascii_case("all")
            || token
                .chars()
                .all(|ch| ch.is_ascii_digit() || ch == '-' || ch == ',')
                && token.chars().any(|ch| ch.is_ascii_digit())
        {
            specs.push(token.to_owned());
        }
    }
    if specs.is_empty() {
        return Ok(None);
    }
    let joined = specs.join(",");
    parse_page_range(&joined, u32::MAX)?;
    Ok(Some(joined))
}
