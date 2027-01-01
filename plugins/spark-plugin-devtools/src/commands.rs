use crate::clock::uuid_hits;
use crate::codec::{b64_encode, url_encode};
use crate::hits::{
    bounded_limit, color_hits, decode_b64_hit, decode_url_hit, encode_hit, json_hits, sha_hits,
    split_command, timestamp_hits,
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
        summary: "Random UUID v4, uppercase, and compact",
        needs_arg: false,
    },
    CommandHelp {
        id: "b64",
        command: "b64",
        usage: "dev b64 <text>",
        summary: "Base64-encode text",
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
        usage: "dev url <text>",
        summary: "Percent-encode a URL component",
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
        usage: "dev ts [epoch]",
        summary: "Current time or Unix epoch as UTC ISO-8601",
        needs_arg: false,
    },
    CommandHelp {
        id: "json",
        command: "json",
        usage: "dev json <raw>",
        summary: "Pretty-print and minify JSON",
        needs_arg: true,
    },
];

pub(crate) fn command_is_uuid(terms: &str) -> bool {
    split_command(terms).0 == "uuid"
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
            "uuid" => uuid_hits(uuid_bytes),
            "b64" => text_or_usage(&rest, "b64", |text| {
                vec![encode_hit(
                    "b64",
                    "Base64",
                    "B64",
                    &b64_encode(text.as_bytes()),
                    text.len(),
                )]
            }),
            "b64d" => text_or_usage(&rest, "b64d", |text| vec![decode_b64_hit(text)]),
            "url" => text_or_usage(&rest, "url", |text| {
                vec![encode_hit(
                    "url",
                    "URL encode",
                    "URL",
                    &url_encode(text),
                    text.len(),
                )]
            }),
            "urld" => text_or_usage(&rest, "urld", |text| vec![decode_url_hit(text)]),
            "sha256" => text_or_usage(&rest, "sha256", sha_hits),
            "color" => text_or_usage(&rest, "color", color_hits),
            "ts" => timestamp_hits(&rest, now_secs, now_millis),
            "json" => text_or_usage(&rest, "json", json_hits),
            _ => {
                if rest.is_empty() && COMMANDS.iter().any(|cmd| cmd.command.starts_with(&command)) {
                    help_hits(&command, limit)
                } else {
                    vec![error_hit(
                        "unknown",
                        format!("Unknown command `{command}`"),
                        "Try dev uuid, dev b64, dev sha256, dev color, dev ts, or dev json",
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
