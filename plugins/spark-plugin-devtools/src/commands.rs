use crate::clock::uuid_hits;
use crate::hits::{
    b64_hits, bounded_limit, color_hits, decode_b64_hit, decode_url_hit, json_hits, sha_hits,
    split_command, timestamp_hits, url_hits,
};

pub(crate) struct DevHit {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: Option<String>,
    pub autocomplete: Option<String>,
    pub preview: Option<String>,
    pub copy_text: String,
    pub score: i64,
}

pub(crate) struct CommandHelp {
    id: &'static str,
    command: &'static str,
    usage: &'static str,
    summary: &'static str,
    needs_arg: bool,
}

pub(crate) const COMMANDS: &[CommandHelp] = &[
    CommandHelp {
        id: "uuid",
        command: "uuid",
        usage: "dev uuid",
        summary: "Generate UUID v4 (or inspect/normalize an existing UUID)",
        needs_arg: false,
    },
    CommandHelp {
        id: "b64",
        command: "b64",
        usage: "dev b64 <text>",
        summary: "Base64-encode text (or `dev b64 decode <b64>`)",
        needs_arg: true,
    },
    CommandHelp {
        id: "b64d",
        command: "b64d",
        usage: "dev b64d <b64>",
        summary: "Base64-decode text",
        needs_arg: true,
    },
    CommandHelp {
        id: "url",
        command: "url",
        usage: "dev url [encode|decode] <text>",
        summary: "Percent-encode or decode a URL component",
        needs_arg: true,
    },
    CommandHelp {
        id: "urld",
        command: "urld",
        usage: "dev urld <text>",
        summary: "Percent-decode a URL component",
        needs_arg: true,
    },
    CommandHelp {
        id: "sha256",
        command: "sha256",
        usage: "dev sha256 <text>",
        summary: "SHA-256 hex digest",
        needs_arg: true,
    },
    CommandHelp {
        id: "color",
        command: "color",
        usage: "dev color #4285F4",
        summary: "Convert HEX and rgb() into HEX, RGB, HSL, and floats",
        needs_arg: true,
    },
    CommandHelp {
        id: "ts",
        command: "ts",
        usage: "dev ts [epoch|iso8601]",
        summary: "Convert Unix timestamp ↔ UTC ISO-8601 (or current time)",
        needs_arg: false,
    },
    CommandHelp {
        id: "json",
        command: "json",
        usage: "dev json [format|minify|validate] <raw>",
        summary: "Pretty-print, minify, and validate JSON",
        needs_arg: true,
    },
];

pub(crate) fn command_is_uuid(terms: &str) -> bool {
    let (cmd, rest) = split_command(terms);
    matches!(cmd.as_str(), "uuid" | "uuid4" | "uuidv4")
        && (rest.is_empty() || rest.eq_ignore_ascii_case("v4"))
}

/// Maps trigger/alias/global query input into canonical `run_dev` command text.
/// Returns `None` for unmatched global queries so global searches never emit error noise.
pub(crate) fn resolve_effective_terms(trigger: Option<&str>, terms: &str) -> Option<String> {
    let trimmed = terms.trim();
    match trigger.map(str::trim).filter(|t| !t.is_empty()) {
        Some(trig) => {
            let lower = trig.to_ascii_lowercase();
            let mapped_cmd = match lower.as_str() {
                "dev" => return Some(trimmed.to_owned()),
                "uuid" => "uuid",
                "json" => "json",
                "url" => "url",
                "urld" => "urld",
                "epoch" | "unix" | "timestamp" => "ts",
                _ => return None,
            };
            if trimmed.is_empty() {
                Some(mapped_cmd.to_owned())
            } else {
                let (head, _) = split_command(trimmed);
                if head == mapped_cmd {
                    Some(trimmed.to_owned())
                } else {
                    Some(format!("{mapped_cmd} {trimmed}"))
                }
            }
        }
        None => {
            if trimmed.is_empty() {
                return None;
            }
            let (head, rest) = split_command(trimmed);
            match head.as_str() {
                "uuid" | "uuid4" | "uuidv4" => Some(if rest.is_empty() {
                    "uuid".into()
                } else {
                    format!("uuid {rest}")
                }),
                "timestamp" | "epoch" | "unix" => Some(if rest.is_empty() {
                    "ts".into()
                } else {
                    format!("ts {rest}")
                }),
                "json" if !rest.is_empty() => Some(format!("json {rest}")),
                "url" if !rest.is_empty() => Some(format!("url {rest}")),
                "urld" if !rest.is_empty() => Some(format!("urld {rest}")),
                _ => None,
            }
        }
    }
}

pub(crate) fn run_dev(
    terms: &str,
    now_secs: u64,
    now_millis: u128,
    uuid_bytes: Option<[u8; 16]>,
    limit: u32,
) -> Vec<DevHit> {
    let limit = bounded_limit(limit, 12, 30);
    let (command, rest) = split_command(terms);
    let mut hits = if command.is_empty() {
        help_hits("", limit)
    } else {
        match command.as_str() {
            "uuid" | "uuid4" | "uuidv4" => uuid_hits(&rest, uuid_bytes),
            "b64" => text_or_usage(&rest, "b64", b64_hits),
            "b64d" => text_or_usage(&rest, "b64d", |text| vec![decode_b64_hit(text)]),
            "url" => text_or_usage(&rest, "url", url_hits),
            "urld" => text_or_usage(&rest, "urld", |text| vec![decode_url_hit(text)]),
            "sha256" => text_or_usage(&rest, "sha256", sha_hits),
            "color" => text_or_usage(&rest, "color", color_hits),
            "ts" | "timestamp" | "epoch" | "unix" => timestamp_hits(&rest, now_secs, now_millis),
            "json" => text_or_usage(&rest, "json", json_hits),
            _ => {
                if rest.is_empty() && COMMANDS.iter().any(|cmd| cmd.command.starts_with(&command)) {
                    help_hits(&command, limit)
                } else {
                    vec![error_hit(
                        "unknown",
                        format!("Unknown command `{command}`"),
                        "Try dev uuid, dev ts, dev json, dev url, dev b64, dev sha256, or dev color",
                    )]
                }
            }
        }
    };
    hits.truncate(limit);
    hits
}

pub(crate) fn text_or_usage(
    rest: &str,
    command: &str,
    build: impl FnOnce(&str) -> Vec<DevHit>,
) -> Vec<DevHit> {
    if rest.is_empty() {
        match COMMANDS.iter().find(|cmd| cmd.command == command) {
            Some(cmd) => vec![usage_hit(cmd)],
            None => vec![error_hit(
                command,
                "Missing argument",
                "This command needs text",
            )],
        }
    } else {
        build(rest)
    }
}

pub(crate) fn help_hits(prefix: &str, limit: usize) -> Vec<DevHit> {
    COMMANDS
        .iter()
        .filter(|cmd| prefix.is_empty() || cmd.command.starts_with(prefix))
        .take(limit)
        .enumerate()
        .map(|(index, cmd)| command_hit(cmd, "dev-help", "DEV", 1_000 - index as i64))
        .collect()
}

pub(crate) fn usage_hit(cmd: &CommandHelp) -> DevHit {
    command_hit(cmd, "dev-usage", "USAGE", 1_000)
}

pub(crate) fn command_hit(cmd: &CommandHelp, id_prefix: &str, badge: &str, score: i64) -> DevHit {
    let autocomplete = if cmd.needs_arg {
        format!("dev {} ", cmd.command)
    } else {
        format!("dev {}", cmd.command)
    };
    DevHit {
        id: format!("{id_prefix}-{}", cmd.id),
        title: cmd.usage.into(),
        subtitle: cmd.summary.into(),
        badge: Some(badge.into()),
        autocomplete: Some(autocomplete),
        preview: Some(cmd.summary.into()),
        copy_text: cmd.usage.into(),
        score,
    }
}

pub(crate) fn error_hit(id: &str, title: impl Into<String>, subtitle: impl Into<String>) -> DevHit {
    let subtitle = subtitle.into();
    DevHit {
        id: format!("dev-error-{id}"),
        title: title.into(),
        subtitle: subtitle.clone(),
        badge: Some("ERR".into()),
        autocomplete: None,
        preview: Some(subtitle.clone()),
        copy_text: subtitle,
        score: 1,
    }
}
