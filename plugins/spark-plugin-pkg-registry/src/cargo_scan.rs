//! Cargo.toml dependency scanner.

use super::cargo_table::{
    read_bare_or_quoted_key, scan_table_line, strip_toml_comment, structural_brace_delta,
};
use super::manifest::{Header, ManifestDep, SrcLine};
use super::toml_lex::{parse_toml_string, quoted_inner, skip_ascii_ws};

pub(super) fn scan_cargo_deps(content: &str) -> Vec<ManifestDep> {
    let lines = source_lines(content);
    let mut section: Option<&'static str> = None;
    let mut index = 0;
    let mut found = Vec::new();
    while index < lines.len() {
        let line = lines[index];
        match classify_header(line.text) {
            Header::Section(next) => {
                section = next;
                index += 1;
                continue;
            }
            Header::NotHeader => {}
        }
        let Some(section_name) = section else {
            index += 1;
            continue;
        };
        let Some((name, _at, kind)) = assignment_rhs_start(line.text) else {
            index += 1;
            continue;
        };
        if kind == b'{' {
            let mut depth = structural_brace_delta(line.text);
            let mut block = vec![line];
            let mut end = index;
            while depth > 0 && end + 1 < lines.len() {
                end += 1;
                depth += structural_brace_delta(lines[end].text);
                block.push(lines[end]);
            }
            if let Some(dep) = dep_from_table(section_name, &name, &block) {
                found.push(dep);
            }
            index = end + 1;
            continue;
        }
        if (kind == b'"' || kind == b'\'')
            && let Some(dep) = dep_from_plain(section_name, line)
        {
            found.push(dep);
        }
        index += 1;
    }
    found
}

fn source_lines(content: &str) -> Vec<SrcLine<'_>> {
    let mut lines = Vec::new();
    let bytes = content.as_bytes();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\n' {
            let mut end = index;
            if end > start && bytes[end - 1] == b'\r' {
                end -= 1;
            }
            lines.push(SrcLine {
                abs: start,
                text: &content[start..end],
            });
            index += 1;
            start = index;
        } else {
            index += 1;
        }
    }
    if start < bytes.len() {
        lines.push(SrcLine {
            abs: start,
            text: &content[start..],
        });
    }
    lines
}

fn classify_header(line: &str) -> Header {
    let code = strip_toml_comment(line).trim();
    if code.len() < 3 || !code.starts_with('[') || !code.ends_with(']') {
        return Header::NotHeader;
    }
    if code.starts_with("[[") {
        return Header::Section(None);
    }
    let inner = code.get(1..code.len() - 1).map_or("", str::trim);
    let section = if eq_ignore_ws(inner, "dependencies") {
        Some("dependencies")
    } else if eq_ignore_ws(inner, "dev-dependencies") {
        Some("dev-dependencies")
    } else if eq_ignore_ws(inner, "build-dependencies") {
        Some("build-dependencies")
    } else if eq_ignore_ws(inner, "workspace.dependencies") {
        Some("workspace.dependencies")
    } else {
        None
    };
    Header::Section(section)
}

fn eq_ignore_ws(input: &str, expected: &str) -> bool {
    input
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .eq(expected.chars())
}

fn assignment_rhs_start(line: &str) -> Option<(String, usize, u8)> {
    let bytes = line.as_bytes();
    let mut index = skip_ascii_ws(bytes, 0);
    if matches!(bytes.get(index), Some(b'#' | b'[')) {
        return None;
    }
    let (name, next) = read_bare_or_quoted_key(bytes, index)?;
    index = skip_ascii_ws(bytes, next);
    if bytes.get(index) != Some(&b'=') {
        return None;
    }
    index = skip_ascii_ws(bytes, index + 1);
    let kind = *bytes.get(index)?;
    Some((name, index, kind))
}

fn dep_from_plain(section: &str, line: SrcLine<'_>) -> Option<ManifestDep> {
    let bytes = line.text.as_bytes();
    let mut index = skip_ascii_ws(bytes, 0);
    let (name, next) = read_bare_or_quoted_key(bytes, index)?;
    index = skip_ascii_ws(bytes, next);
    if bytes.get(index) != Some(&b'=') {
        return None;
    }
    index = skip_ascii_ws(bytes, index + 1);
    if !matches!(bytes.get(index), Some(b'"' | b'\'')) {
        return None;
    }
    let (end, _) = parse_toml_string(bytes, index)?;
    let (rel_start, rel_end) = quoted_inner(bytes, index, end)?;
    let version_req = line.text.get(rel_start..rel_end)?.to_owned();
    if version_req.is_empty() {
        return None;
    }
    Some(ManifestDep {
        name,
        section: section.to_owned(),
        version_req,
        inner: (line.abs + rel_start)..(line.abs + rel_end),
    })
}

fn dep_from_table(section: &str, name: &str, lines: &[SrcLine<'_>]) -> Option<ManifestDep> {
    if name.is_empty() {
        return None;
    }
    let mut depth = 0i32;
    let mut skip = false;
    let mut version = None;
    for line in lines {
        scan_table_line(*line, &mut depth, &mut skip, &mut version);
    }
    if skip {
        return None;
    }
    let (inner, version_req) = version?;
    if version_req.is_empty() {
        return None;
    }
    Some(ManifestDep {
        name: name.to_owned(),
        section: section.to_owned(),
        version_req,
        inner,
    })
}
