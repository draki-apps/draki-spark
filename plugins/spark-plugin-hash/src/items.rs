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
        command_mode(host, Cmd::Hash, text)?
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
    let digests = digest_file(host, payload)?;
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
        return file_rows(host, &front, expected.as_deref(), focus);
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
    let stat = host.fs_stat(path)?;
    if !stat.exists {
        return Ok(vec![hint("File not found", path)]);
    }
    if !stat.is_file {
        return Ok(vec![hint("Not a file", path)]);
    }
    let digests = digest_file(host, path)?;
    let mut rows = digest_rows(&digests, focus, Some(path));
    if let Some(expected) = expected {
        rows.insert(0, verify_row(expected, &digests, path));
    }
    if stat.size <= 256 * 1024
        && !host.is_canceled()
        && let Ok(bytes) = host.fs_read_bytes(path)
    {
        rows.extend(base64_byte_rows(&file_name(path), &bytes));
    }
    if host.is_canceled() {
        return Err("cancelled".to_owned());
    }
    Ok(rows)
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
        return (front.trim().to_owned(), Some(last.trim().to_owned()));
    }
    (rest.to_owned(), None)
}

fn looks_like_path(raw: &str) -> bool {
    let raw = raw.trim();
    raw.starts_with('/') || raw.starts_with('~') || raw.starts_with("./") || raw.starts_with("../")
}

fn selected_file(host: &impl HostApi) -> Option<String> {
    let context = host.get_context().ok()?;
    context
        .selected_files
        .into_iter()
        .find(|path| !path.is_empty())
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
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
