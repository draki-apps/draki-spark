use std::path::Path;

use super::index::AppEntry;
use super::localize::extend_keywords;

const LNK_HEADER_SIZE: usize = 0x4C;
const LNK_CLSID: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];

/// Extracts the target path from an MS-SHLLINK (`.lnk`) binary payload when present.
pub(super) fn parse_lnk_target(bytes: &[u8]) -> Option<String> {
    if bytes.len() < LNK_HEADER_SIZE {
        return None;
    }
    let header_size = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    if header_size != LNK_HEADER_SIZE || bytes[4..20] != LNK_CLSID {
        return None;
    }
    let flags = u32::from_le_bytes(bytes[20..24].try_into().ok()?);
    let mut cursor = LNK_HEADER_SIZE;
    if flags & 0x01 != 0 {
        let id_len = u16::from_le_bytes(bytes.get(cursor..cursor + 2)?.try_into().ok()?) as usize;
        cursor = cursor.checked_add(2)?.checked_add(id_len)?;
    }
    if flags & 0x02 == 0 {
        return None;
    }
    let info_size = u32::from_le_bytes(bytes.get(cursor..cursor + 4)?.try_into().ok()?) as usize;
    if info_size < 28 {
        return None;
    }
    let info = bytes.get(cursor..cursor.checked_add(info_size)?)?;
    let hdr_len = u32::from_le_bytes(info[4..8].try_into().ok()?) as usize;
    if u32::from_le_bytes(info[8..12].try_into().ok()?) & 0x01 == 0 {
        return None;
    }
    if hdr_len >= 0x24 && info.len() >= 36 {
        let uni_off = u32::from_le_bytes(info[28..32].try_into().ok()?) as usize;
        let uni_suffix_off = u32::from_le_bytes(info[32..36].try_into().ok()?) as usize;
        if uni_off > 0
            && let Some(base) = info.get(uni_off..).and_then(read_utf16le_nul)
        {
            let suffix = (uni_suffix_off > 0)
                .then(|| info.get(uni_suffix_off..).and_then(read_utf16le_nul))
                .flatten()
                .unwrap_or_default();
            if let Some(joined) = join_lnk_base_and_suffix(&base, &suffix) {
                return Some(joined);
            }
        }
    }
    let ansi_off = u32::from_le_bytes(info[16..20].try_into().ok()?) as usize;
    let ansi_suffix_off = u32::from_le_bytes(info[24..28].try_into().ok()?) as usize;
    let base = read_ansi_nul(info.get(ansi_off..)?)?;
    let suffix = (ansi_suffix_off > 0)
        .then(|| info.get(ansi_suffix_off..).and_then(read_ansi_nul))
        .flatten()
        .unwrap_or_default();
    join_lnk_base_and_suffix(&base, &suffix)
}

fn read_ansi_nul(tail: &[u8]) -> Option<String> {
    let end = tail.iter().position(|b| *b == 0).unwrap_or(tail.len());
    Some(String::from_utf8_lossy(&tail[..end]).into_owned())
}

fn read_utf16le_nul(bytes: &[u8]) -> Option<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|u| *u != 0)
        .collect();
    String::from_utf16(&units).ok()
}

fn join_lnk_base_and_suffix(base: &str, suffix: &str) -> Option<String> {
    let base = base.trim();
    let suffix = suffix.trim();
    let combined = match (base.is_empty(), suffix.is_empty()) {
        (true, true) => return None,
        (false, true) => base.to_owned(),
        (true, false) => suffix.to_owned(),
        (false, false) if base.ends_with(['\\', '/']) || suffix.starts_with(['\\', '/']) => {
            format!("{base}{suffix}")
        }
        (false, false) => format!(r"{base}\{suffix}"),
    };
    (!combined.is_empty()).then_some(combined)
}

pub(super) fn windows_file_stem(raw_path: &str) -> Option<&str> {
    let file = raw_path.rsplit(['\\', '/']).next()?;
    let (stem, _) = file.rsplit_once('.').unwrap_or((file, ""));
    let stem = stem.trim();
    (!stem.is_empty()).then_some(stem)
}

pub(super) fn parse_appx_manifest(pkg_dir: &Path, xml: &str) -> Vec<(AppEntry, Option<String>)> {
    if xml.contains("<Framework>true</Framework>") || xml.contains("ResourcePackage=\"true\"") {
        return Vec::new();
    }
    let identity = xml_tag_attr(xml, "Identity", "Name");
    let prop_name = xml_element_text(xml, "DisplayName").filter(|v| !is_ms_resource(v));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = find_open_tag(rest, "Application") {
        let after = &rest[start..];
        let Some(end) = after.find("</Application>") else {
            break;
        };
        let block = &after[..end];
        rest = &after[end + "</Application>".len()..];
        if xml_attr_in_tag(block, "AppListEntry").is_some_and(|v| v.eq_ignore_ascii_case("none")) {
            continue;
        }
        let Some(exe_rel) = xml_tag_attr(block, "Application", "Executable")
            .filter(|exe| is_safe_appx_executable(exe))
        else {
            continue;
        };
        let vis_name = xml_attr_in_tag(block, "DisplayName").filter(|v| !is_ms_resource(v));
        let exe_stem = windows_file_stem(&exe_rel).map(ToOwned::to_owned);
        let fallback = identity
            .as_deref()
            .and_then(|id| id.rsplit('.').next())
            .or(exe_stem.as_deref())
            .unwrap_or("App");
        let name = vis_name
            .or_else(|| prop_name.clone())
            .unwrap_or_else(|| fallback.to_string());
        let exe_path = pkg_dir.join(
            exe_rel
                .trim()
                .replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR),
        );
        let mut keywords = Vec::new();
        let mut aliases = Vec::new();
        if let Some(id) = &identity {
            aliases.push(id.clone());
            if let Some(tail) = id.rsplit('.').next() {
                aliases.push(tail.to_string());
            }
        }
        if let Some(stem) = &exe_stem {
            aliases.push(stem.clone());
        }
        extend_keywords(&mut keywords, &name, aliases);
        out.push((
            AppEntry {
                name,
                path: exe_path.to_string_lossy().into_owned(),
                bundle_id: identity.clone(),
                is_setting: false,
                keywords,
            },
            exe_stem,
        ));
    }
    out
}

fn is_ms_resource(value: &str) -> bool {
    value
        .trim()
        .to_ascii_lowercase()
        .starts_with("ms-resource:")
}

fn xml_element_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{tag}>"))?;
    let text = xml[start..start + end].trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub(super) fn is_safe_appx_executable(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with(['/', '\\'])
        || trimmed.contains(':')
        || trimmed.chars().any(char::is_control)
        || Path::new(trimmed).is_absolute()
    {
        return false;
    }
    let mut has_segment = false;
    for seg in trimmed.split(['/', '\\']) {
        if seg.is_empty() || seg == "." || seg == ".." {
            return false;
        }
        has_segment = true;
    }
    has_segment
}

fn find_open_tag(xml: &str, tag: &str) -> Option<usize> {
    let prefix = format!("<{tag}");
    let mut offset = 0;
    while let Some(rel) = xml[offset..].find(&prefix) {
        let idx = offset + rel;
        let after_tag = idx + prefix.len();
        if xml
            .as_bytes()
            .get(after_tag)
            .is_some_and(u8::is_ascii_whitespace)
        {
            return Some(idx);
        }
        offset = after_tag;
    }
    None
}

fn xml_tag_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let start = find_open_tag(xml, tag)?;
    let tag_body = &xml[start..];
    xml_attr_in_tag(&tag_body[..tag_body.find('>')?], attr)
}

pub(super) fn xml_attr_in_tag(fragment: &str, attr: &str) -> Option<String> {
    let pattern = format!("{attr}=\"");
    let mut offset = 0;
    while let Some(rel) = fragment[offset..].find(&pattern) {
        let idx = offset + rel;
        let val_start = idx + pattern.len();
        let end = fragment[val_start..].find('"')?;
        if idx > 0 && fragment.as_bytes()[idx - 1].is_ascii_whitespace() {
            let val = fragment[val_start..val_start + end].trim();
            return (!val.is_empty()).then(|| val.to_string());
        }
        offset = val_start + end + 1;
    }
    None
}
