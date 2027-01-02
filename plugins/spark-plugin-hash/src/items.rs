//! Hash and Base64 query rows.

use spark_plugin_guest::{HostApi, QueryInput, ResultItem};

use super::codec::{base64_byte_rows, base64_rows};
use super::digest::{Algo, Digests, digest_file, is_checksum_hex, looks_like_base64};
use super::rows::{digest_rows, hint, text_rows, verify_row};

#[derive(Clone, Copy)]
enum Cmd {
    Hash,
    B64,
    Sha256,
    Md5,
    Sha1,
    Sha512,
    Sm3,
    Blake,
}

impl Cmd {
    fn focus(self) -> Option<Algo> {
        match self {
            Self::Sha256 => Some(Algo::Sha256),
            Self::Md5 => Some(Algo::Md5),
            Self::Sha1 => Some(Algo::Sha1),
            Self::Sha512 => Some(Algo::Sha512),
            Self::Sm3 => Some(Algo::Sm3),
            Self::Blake => Some(Algo::Blake),
            Self::Hash | Self::B64 => None,
        }
    }

    fn is_base64(self) -> bool {
        matches!(self, Self::B64)
    }
}

const COMMANDS: &[(&str, Cmd)] = &[
    ("base64", Cmd::B64),
    ("blake2b-256", Cmd::Blake),
    ("blake2b256", Cmd::Blake),
    ("blake2b", Cmd::Blake),
    ("blake2", Cmd::Blake),
    ("sha256", Cmd::Sha256),
    ("sha512", Cmd::Sha512),
    ("sha1", Cmd::Sha1),
    ("md5", Cmd::Md5),
    ("sm3", Cmd::Sm3),
    ("b64", Cmd::B64),
    ("hash", Cmd::Hash),
];

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    let triggered = matches!(trigger.to_ascii_lowercase().as_str(), "hash" | "b64");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let text = input.terms.trim();
    let items = if triggered && trigger.eq_ignore_ascii_case("b64") {
        b64_mode(host, text)?
    } else if triggered {
        if let Some((sub_cmd, sub_rest)) = match_command(text)
            && (!sub_rest.is_empty() || selected_file(host).is_some())
        {
            command_mode(host, sub_cmd, sub_rest)?
        } else {
            command_mode(host, Cmd::Hash, text)?
        }
    } else if text.is_empty() {
        Vec::new()
    } else if let Some((cmd, rest)) = match_command(text) {
        command_mode(host, cmd, rest)?
    } else if is_checksum_hex(text) {
        if let Some(path) = selected_file(host) {
            file_rows(host, &path, Some(text), None)?
        } else {
            text_rows(text, None)
        }
    } else if looks_like_base64(text) {
        base64_rows(text)
    } else {
        Vec::new()
    };
    Ok(limit(items, input.limit))
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<spark_plugin_guest::ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    let algo =
        parse_compute(action_id).ok_or_else(|| format!("unsupported hash action `{action_id}`"))?;
    if payload.trim().is_empty() {
        return Err("missing file path".to_owned());
    }
    let resolved = resolve_path(host, payload);
    let digests = digest_file(host, &resolved).map_err(|err| sanitize_error(&err, &resolved))?;
    let text = if algo == Algo::All {
        format_digests(&digests)
    } else {
        digests.get(algo).to_owned()
    };
    let preview = if algo == Algo::All {
        digests.sha256.as_str()
    } else {
        text.as_str()
    };
    Ok(spark_plugin_guest::ActionOutcome {
        close_launcher: true,
        toast: Some(copied_toast(algo.label(), preview)),
        copy_text: Some(text),
        open_url: None,
        replace_query: None,
        refresh_results: false,
    })
}

fn b64_mode(host: &impl HostApi, text: &str) -> Result<Vec<ResultItem>, String> {
    command_mode(host, Cmd::B64, text)
}

fn command_mode(host: &impl HostApi, cmd: Cmd, rest: &str) -> Result<Vec<ResultItem>, String> {
    if cmd.is_base64() {
        return Ok(if rest.is_empty() {
            vec![hint(
                "Enter text to encode or decode",
                "b64 <text> or base64 <text>",
            )]
        } else {
            base64_rows(rest)
        });
    }
    let focus = cmd.focus();
    if rest.is_empty() {
        return match selected_file(host) {
            Some(path) => file_rows(host, &path, None, focus),
            None => Ok(vec![hint(
                "Hash text or a file",
                "Type text, a checksum, or hash /path/to/file",
            )]),
        };
    }
    let (front, expected) = split_expected(rest);
    if looks_like_path(&front) {
        let resolved = resolve_path(host, &front);
        return file_rows(host, &resolved, expected.as_deref(), focus);
    }
    if expected.is_none()
        && is_checksum_hex(rest)
        && let Some(path) = selected_file(host)
    {
        return file_rows(host, &path, Some(rest), focus);
    }
    Ok(text_rows(rest, focus))
}

fn file_rows(
    host: &impl HostApi,
    path: &str,
    expected: Option<&str>,
    focus: Option<Algo>,
) -> Result<Vec<ResultItem>, String> {
    let label = file_name(path);
    let stat = match host.fs_stat(path) {
        Ok(stat) => stat,
        Err(err) => {
            if is_cancelled_err(host, &err) {
                return Err("cancelled".to_owned());
            }
            let detail = sanitize_error(&err, path);
            return Ok(vec![hint(
                "Cannot read file",
                &format!("{label}: {detail}"),
            )]);
        }
    };
    if !stat.exists {
        return Ok(vec![hint("File not found", &label)]);
    }
    if !stat.is_file {
        return Ok(vec![hint("Not a file", &label)]);
    }
    let digests = match digest_file(host, path) {
        Ok(digests) => digests,
        Err(err) => {
            if is_cancelled_err(host, &err) {
                return Err("cancelled".to_owned());
            }
            let detail = sanitize_error(&err, path);
            return Ok(vec![hint(
                "Cannot hash file",
                &format!("{label}: {detail}"),
            )]);
        }
    };
    let mut rows = digest_rows(&digests, focus, Some(path));
    if let Some(expected) = expected {
        rows.insert(0, verify_row(expected, &digests, path));
    }
    if stat.size <= 256 * 1024
        && !host.is_canceled()
        && let Ok(bytes) = host.fs_read_bytes(path)
    {
        rows.extend(base64_byte_rows(&label, &bytes));
    }
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    Ok(rows)
}

fn is_cancelled_err(host: &impl HostApi, err: &str) -> bool {
    host.is_canceled()
        || err.eq_ignore_ascii_case("cancelled")
        || err.eq_ignore_ascii_case("canceled")
}

fn sanitize_error(err: &str, path: &str) -> String {
    if err.eq_ignore_ascii_case("cancelled") || err.eq_ignore_ascii_case("canceled") {
        return "cancelled".to_owned();
    }
    let trimmed = unquote_path(path);
    if trimmed.is_empty() {
        return err.trim().to_owned();
    }
    err.replace(trimmed, &file_name(trimmed)).trim().to_owned()
}

fn match_command(input: &str) -> Option<(Cmd, &str)> {
    let trimmed = input.trim();
    for (name, cmd) in COMMANDS {
        let mut chars = trimmed.chars();
        let mut matched = true;
        for expected in name.chars() {
            match chars.next() {
                Some(actual) if actual.eq_ignore_ascii_case(&expected) => {}
                _ => {
                    matched = false;
                    break;
                }
            }
        }
        if !matched {
            continue;
        }
        let rest = chars.as_str();
        if rest.is_empty() || rest.starts_with(|ch: char| ch.is_whitespace()) {
            return Some((*cmd, rest.trim()));
        }
    }
    None
}

fn split_expected(rest: &str) -> (String, Option<String>) {
    let rest = rest.trim();
    if let Some((front, last)) = rest.rsplit_once(char::is_whitespace)
        && is_checksum_hex(last.trim())
    {
        return (unquote_path(front).to_owned(), Some(last.trim().to_owned()));
    }
    (unquote_path(rest).to_owned(), None)
}

fn unquote_path(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

fn looks_like_path(raw: &str) -> bool {
    let raw = unquote_path(raw);
    let bytes = raw.as_bytes();
    let windows_drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    raw.starts_with('/')
        || raw == "~"
        || raw.starts_with("~/")
        || raw.starts_with("~\\")
        || raw.starts_with("./")
        || raw.starts_with("../")
        || raw.starts_with(".\\")
        || raw.starts_with("..\\")
        || raw.starts_with("\\\\")
        || windows_drive
}

fn resolve_path(host: &impl HostApi, raw: &str) -> String {
    let cleaned = unquote_path(raw);
    expand_tilde(host, cleaned).unwrap_or_else(|| cleaned.to_owned())
}

fn expand_tilde(host: &impl HostApi, cleaned: &str) -> Option<String> {
    let is_tilde = cleaned == "~" || cleaned.starts_with("~/") || cleaned.starts_with("~\\");
    if !is_tilde {
        return None;
    }
    let raw_home = host.get_context().ok()?.home_dir?;
    let home = raw_home.trim_end_matches(['/', '\\']);
    if home.is_empty() {
        return None;
    }
    if cleaned == "~" {
        return Some(home.to_owned());
    }
    let sep = if home.contains('\\') && !home.contains('/') {
        '\\'
    } else {
        '/'
    };
    Some(format!("{home}{sep}{}", &cleaned[2..]))
}

fn selected_file(host: &impl HostApi) -> Option<String> {
    let context = host.get_context().ok()?;
    context
        .selected_files
        .into_iter()
        .find(|path| !path.is_empty())
}

fn file_name(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn format_digests(digests: &Digests) -> String {
    super::digest::ALGOS
        .into_iter()
        .map(|algo| format!("{}  {}", algo.label(), digests.get(algo)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn copied_toast(label: &str, digest: &str) -> String {
    let preview: String = digest.chars().take(12).collect();
    if digest.chars().count() > 12 {
        format!("Copied {label}: {preview}…")
    } else {
        format!("Copied {label}: {digest}")
    }
}

fn parse_compute(action_id: &str) -> Option<Algo> {
    match action_id {
        "compute-sha256" => Some(Algo::Sha256),
        "compute-md5" => Some(Algo::Md5),
        "compute-sha1" => Some(Algo::Sha1),
        "compute-sha512" => Some(Algo::Sha512),
        "compute-blake2b256" => Some(Algo::Blake),
        "compute-sm3" => Some(Algo::Sm3),
        "compute-all" => Some(Algo::All),
        _ => None,
    }
}

fn limit(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    items
}
