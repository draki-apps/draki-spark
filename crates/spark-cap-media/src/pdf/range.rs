//! Page-range parsing. Ranges are capped at [`MAX_EXPORT_PAGES`](super::limits::MAX_EXPORT_PAGES).

use super::limits::MAX_EXPORT_PAGES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRangeError;

pub fn parse_page_range(spec: &str, total_pages: u32) -> Result<Vec<u32>, PageRangeError> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(parse_page_range(&"1,".repeat(3_000), 10).is_err());
    }

    #[test]
    fn page_range_clamps_to_max_export_pages() {
        let ranged = parse_page_range("1-500", 500).unwrap();
        assert_eq!(ranged.len(), MAX_EXPORT_PAGES as usize);
        assert_eq!(ranged.first().copied(), Some(1));
        assert_eq!(ranged.last().copied(), Some(MAX_EXPORT_PAGES));
        let all = parse_page_range("all", 250).unwrap();
        assert_eq!(all.len(), MAX_EXPORT_PAGES as usize);
        assert_eq!(parse_page_range("all", 0).unwrap(), Vec::<u32>::new());
    }
}
