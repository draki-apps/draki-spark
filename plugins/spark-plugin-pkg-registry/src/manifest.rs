//! Cargo.toml and package.json dependency edits.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegistryKind {
    Crates,
    Npm,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredDep {
    pub name: String,
    pub version_req: String,
    pub section: String,
}

pub(super) struct ManifestDep {
    pub(super) name: String,
    pub(super) section: String,
    pub(super) version_req: String,
    pub(super) inner: Range<usize>,
}

pub(super) enum Header {
    NotHeader,
    Section(Option<&'static str>),
}

pub(super) enum JsonFrame {
    Object { key: Option<String> },
    Array,
}

struct SemVer {
    parts: Vec<u64>,
    pre: Vec<PreSeg>,
}

enum PreSeg {
    Num(u64),
    Text(String),
}

#[derive(Clone, Copy)]
pub(super) struct SrcLine<'a> {
    pub(super) abs: usize,
    pub(super) text: &'a str,
}

pub fn parse_manifest(kind: RegistryKind, content: &str) -> Vec<DeclaredDep> {
    let deps = match kind {
        RegistryKind::Crates => super::cargo_scan::scan_cargo_deps(content),
        RegistryKind::Npm => super::npm_scan::scan_package_json(content),
    };
    deps.into_iter()
        .map(|dep| DeclaredDep {
            name: dep.name,
            version_req: dep.version_req,
            section: dep.section,
        })
        .collect()
}

pub fn update_cargo_toml_versions(content: &str, updates: &[(String, String)]) -> (String, usize) {
    apply_version_updates(
        content,
        &super::cargo_scan::scan_cargo_deps(content),
        updates,
    )
}

pub fn update_package_json_versions(
    content: &str,
    updates: &[(String, String)],
) -> (String, usize) {
    apply_version_updates(
        content,
        &super::npm_scan::scan_package_json(content),
        updates,
    )
}

pub fn apply_version_updates(
    content: &str,
    deps: &[ManifestDep],
    updates: &[(String, String)],
) -> (String, usize) {
    let map = update_map(updates);
    let mut edits = Vec::new();
    for dep in deps {
        let Some(latest) = map.get(dep.name.as_str()) else {
            continue;
        };
        if canonical_version(latest).is_empty() {
            continue;
        }
        let Some(old) = content.get(dep.inner.clone()) else {
            continue;
        };
        if old != dep.version_req {
            continue;
        }
        let styled = restyle(old, latest);
        if styled != old {
            edits.push((dep.inner.start, dep.inner.end, styled));
        }
    }
    apply_edits(content, edits)
}

fn update_map(updates: &[(String, String)]) -> HashMap<&str, &str> {
    updates
        .iter()
        .map(|(name, version)| (name.as_str(), version.as_str()))
        .collect()
}

fn apply_edits(content: &str, mut edits: Vec<(usize, usize, String)>) -> (String, usize) {
    edits.sort_by_key(|edit| edit.0);
    let mut out = String::with_capacity(content.len());
    let mut cursor = 0;
    let mut count = 0;
    for (start, end, text) in edits {
        if start < cursor || end > content.len() || start > end {
            continue;
        }
        out.push_str(&content[cursor..start]);
        out.push_str(&text);
        cursor = end;
        count += 1;
    }
    out.push_str(&content[cursor..]);
    (out, count)
}

pub fn restyle(old_req: &str, latest: &str) -> String {
    let trimmed = old_req.trim();
    let prefix = operator_prefix(trimmed);
    let spaced = !prefix.is_empty() && trimmed[prefix.len()..].starts_with(char::is_whitespace);
    let version = canonical_version(latest);
    if spaced {
        format!("{prefix} {version}")
    } else {
        format!("{prefix}{version}")
    }
}

pub fn canonical_version(latest: &str) -> String {
    strip_operator(latest.trim())
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_owned()
}

fn operator_prefix(req: &str) -> &str {
    let req = req.trim();
    for prefix in [">>=", ">=", "<=", "==", "^", "~", "=", ">", "<"] {
        if req.starts_with(prefix) {
            return prefix;
        }
    }
    ""
}

fn strip_operator(req: &str) -> &str {
    let req = req.trim();
    for prefix in [">>=", ">=", "<=", "==", "^", "~", "=", ">", "<"] {
        if let Some(rest) = req.strip_prefix(prefix) {
            return rest.trim_start();
        }
    }
    req
}

pub fn is_outdated(declared_req: &str, latest: &str) -> bool {
    let Some(declared) = parse_requirement_version(declared_req) else {
        return false;
    };
    let Some(latest) = parse_semver(latest) else {
        return false;
    };
    semver_is_newer(&latest, &declared)
}

fn parse_requirement_version(req: &str) -> Option<SemVer> {
    let trimmed = req.trim();
    if trimmed.is_empty() || trimmed == "*" || trimmed.eq_ignore_ascii_case("latest") {
        return None;
    }
    let stripped = strip_operator(trimmed).trim();
    if stripped.is_empty()
        || stripped.contains('*')
        || stripped.contains('x')
        || stripped.contains('X')
    {
        return None;
    }
    let token = stripped.split_whitespace().next().unwrap_or(stripped);
    let token = token.split(',').next().unwrap_or(token).trim();
    parse_semver(token)
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let raw = raw.trim().trim_start_matches(['v', 'V']);
    if raw.is_empty() {
        return None;
    }
    let (core, pre) = match raw.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (raw, None),
    };
    let core = core.split('+').next().unwrap_or(core);
    if core.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for piece in core.split('.') {
        if piece.is_empty() || !piece.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        parts.push(piece.parse().ok()?);
    }
    let pre = if let Some(pre) = pre {
        let pre = pre.split('+').next().unwrap_or(pre);
        pre.split('.')
            .filter(|segment| !segment.is_empty())
            .map(|segment| {
                let numeric = segment.chars().all(|ch| ch.is_ascii_digit());
                if numeric && !(segment.len() > 1 && segment.starts_with('0')) {
                    PreSeg::Num(segment.parse().unwrap_or(0))
                } else {
                    PreSeg::Text(segment.to_owned())
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    Some(SemVer { parts, pre })
}

fn semver_is_newer(latest: &SemVer, declared: &SemVer) -> bool {
    cmp_semver(latest, declared) == Ordering::Greater
}

fn cmp_semver(left: &SemVer, right: &SemVer) -> Ordering {
    let len = left.parts.len().max(right.parts.len());
    for index in 0..len {
        let left_part = left.parts.get(index).copied().unwrap_or(0);
        let right_part = right.parts.get(index).copied().unwrap_or(0);
        if left_part != right_part {
            return left_part.cmp(&right_part);
        }
    }
    match (left.pre.is_empty(), right.pre.is_empty()) {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (true, true) => Ordering::Equal,
        (false, false) => cmp_pre(&left.pre, &right.pre),
    }
}

fn cmp_pre(left: &[PreSeg], right: &[PreSeg]) -> Ordering {
    let len = left.len().min(right.len());
    for index in 0..len {
        let order = match (&left[index], &right[index]) {
            (PreSeg::Num(left), PreSeg::Num(right)) => left.cmp(right),
            (PreSeg::Text(left), PreSeg::Text(right)) => left.cmp(right),
            (PreSeg::Num(_), PreSeg::Text(_)) => Ordering::Less,
            (PreSeg::Text(_), PreSeg::Num(_)) => Ordering::Greater,
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}
