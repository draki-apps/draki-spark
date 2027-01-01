//! Allowlisted ripgrep argument parser. User text never reaches a shell.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepQuery {
    pub pattern: String,
    pub args: Vec<String>,
    pub path_override: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepReject {
    pub title: String,
    pub subtitle: String,
}

pub fn parse_grep_args(input: &str) -> Result<GrepQuery, GrepReject> {
    let tokens = tokenize(input).map_err(|message| GrepReject {
        title: "Could not parse ripgrep arguments".to_owned(),
        subtitle: message,
    })?;
    let mut args = Vec::new();
    let mut positionals = Vec::new();
    let mut index = 0;
    let mut ended = false;
    while index < tokens.len() {
        let token = tokens[index].clone();
        if ended {
            positionals.push(token);
            index += 1;
            continue;
        }
        if token == "--" {
            ended = true;
            index += 1;
            continue;
        }
        if let Some(body) = token.strip_prefix("--") {
            if body.is_empty() {
                return Err(unsupported_flag(&token));
            }
            args.extend(parse_long(&token, body, &tokens, &mut index)?);
            index += 1;
            continue;
        }
        if let Some(cluster) = token.strip_prefix('-')
            && token != "-"
        {
            args.extend(parse_short(cluster, &tokens, &mut index)?);
            index += 1;
            continue;
        }
        positionals.push(token);
        index += 1;
    }
    if positionals.len() == 1 && looks_like_path(&positionals[0]) {
        return Err(GrepReject {
            title: "Enter a search pattern".to_owned(),
            subtitle: format!(
                "Searching inside {} — type text after a space",
                positionals[0]
            ),
        });
    }
    let path_override = if positionals.len() >= 2 && looks_like_path(&positionals[0]) {
        Some(positionals.remove(0))
    } else {
        None
    };
    let pattern = positionals.join(" ");
    if pattern.trim().is_empty() {
        return Err(GrepReject {
            title: "Enter a search pattern".to_owned(),
            subtitle: "Flags are optional, for example -t rust -i TODO".to_owned(),
        });
    }
    Ok(GrepQuery {
        pattern,
        args,
        path_override,
    })
}

pub(crate) fn is_windows_drive_path(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}

fn looks_like_path(token: &str) -> bool {
    if token.len() > 1024 || token.bytes().any(|byte| matches!(byte, 0 | b'\n' | b'\r')) {
        return false;
    }
    token == "~"
        || token.starts_with("~/")
        || token.starts_with("~\\")
        || token.starts_with('/')
        || is_windows_drive_path(token)
}

fn parse_long(
    token: &str,
    body: &str,
    tokens: &[String],
    index: &mut usize,
) -> Result<Vec<String>, GrepReject> {
    let (name, inline) = match body.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (body, None),
    };
    if name.is_empty() {
        return Err(unsupported_flag(token));
    }
    if is_dangerous(name) {
        return Err(dangerous_flag(token));
    }
    match name {
        "ignore-case" | "case-sensitive" | "fixed-strings" | "word-regexp" | "no-ignore"
        | "hidden" => {
            if inline.is_some() {
                return Err(unsupported_flag(token));
            }
            Ok(vec![format!("--{name}")])
        }
        "type" | "glob" => {
            let value = if let Some(value) = inline {
                value.to_owned()
            } else {
                *index += 1;
                tokens
                    .get(*index)
                    .cloned()
                    .ok_or_else(|| missing_value(name))?
            };
            validate_value(name, &value)?;
            Ok(vec![format!("--{name}"), value])
        }
        _ => Err(unsupported_flag(token)),
    }
}

fn parse_short(
    cluster: &str,
    tokens: &[String],
    index: &mut usize,
) -> Result<Vec<String>, GrepReject> {
    if cluster.is_empty() {
        return Err(unsupported_flag("-"));
    }
    let chars: Vec<char> = cluster.chars().collect();
    let mut out = Vec::new();
    for (offset, ch) in chars.iter().copied().enumerate() {
        if is_dangerous_short(ch) {
            return Err(dangerous_flag(&format!("-{ch}")));
        }
        match ch {
            'i' => out.push("--ignore-case".to_owned()),
            's' => out.push("--case-sensitive".to_owned()),
            'F' => out.push("--fixed-strings".to_owned()),
            'w' => out.push("--word-regexp".to_owned()),
            't' | 'g' => {
                let name = if ch == 't' { "type" } else { "glob" };
                let attached: String = chars[offset + 1..].iter().collect();
                let value = if !attached.is_empty() {
                    attached
                } else {
                    *index += 1;
                    tokens
                        .get(*index)
                        .cloned()
                        .ok_or_else(|| missing_value(name))?
                };
                validate_value(name, &value)?;
                out.push(format!("--{name}"));
                out.push(value);
                return Ok(out);
            }
            _ => return Err(unsupported_flag(&format!("-{ch}"))),
        }
    }
    Ok(out)
}

fn is_dangerous(name: &str) -> bool {
    matches!(
        name,
        "pre" | "pre-glob" | "hostname-bin" | "file" | "files" | "config" | "glob-file"
    )
}

fn is_dangerous_short(ch: char) -> bool {
    ch == 'f'
}

fn validate_value(name: &str, value: &str) -> Result<(), GrepReject> {
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch == '\0' || ch == '\n' || ch == '\r')
        || value.chars().count() > 512
    {
        return Err(GrepReject {
            title: "Invalid flag value".to_owned(),
            subtitle: format!("`{name}` needs a short non-empty value"),
        });
    }
    if value.starts_with('-') {
        return Err(GrepReject {
            title: "Invalid flag value".to_owned(),
            subtitle: format!("`{name}` value `{value}` looks like a flag"),
        });
    }
    if name == "type"
        && !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '-'))
    {
        return Err(GrepReject {
            title: "Invalid type".to_owned(),
            subtitle: format!("`{value}` is not a ripgrep file type"),
        });
    }
    Ok(())
}

fn dangerous_flag(flag: &str) -> GrepReject {
    GrepReject {
        title: "Flag not allowed".to_owned(),
        subtitle: format!("`{flag}` can run arbitrary commands and is blocked"),
    }
}

fn unsupported_flag(flag: &str) -> GrepReject {
    GrepReject {
        title: "Unsupported flag".to_owned(),
        subtitle: format!(
            "`{flag}` is not supported; use -t, -g, -i, -s, -F, -w, --no-ignore, or --hidden"
        ),
    }
}

fn missing_value(name: &str) -> GrepReject {
    GrepReject {
        title: "Missing flag value".to_owned(),
        subtitle: format!("`{name}` needs a value"),
    }
}

pub fn tokenize(input: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut buf = String::new();
    let mut chars = input.chars().peekable();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    while let Some(ch) = chars.next() {
        if let Some(active) = quote {
            if ch == '\\' && active == '"' {
                match chars.next() {
                    Some(escaped) => buf.push(escaped),
                    None => return Err("Trailing backslash".to_owned()),
                }
            } else if ch == active {
                quote = None;
            } else {
                buf.push(ch);
            }
            in_token = true;
            continue;
        }
        if ch == '\\' {
            match chars.next() {
                Some(escaped) => {
                    buf.push(escaped);
                    in_token = true;
                }
                None => return Err("Trailing backslash".to_owned()),
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            in_token = true;
            continue;
        }
        if ch.is_whitespace() {
            if in_token {
                tokens.push(std::mem::take(&mut buf));
                in_token = false;
            }
            continue;
        }
        buf.push(ch);
        in_token = true;
    }
    if quote.is_some() {
        return Err("Unclosed quote".to_owned());
    }
    if in_token {
        tokens.push(buf);
    }
    Ok(tokens)
}

pub fn rg_command_args(query: &GrepQuery, root: &str) -> Vec<String> {
    let mut args = vec![
        "--vimgrep".to_owned(),
        "--no-heading".to_owned(),
        "--color".to_owned(),
        "never".to_owned(),
        "--max-count".to_owned(),
        "5".to_owned(),
        "--max-filesize".to_owned(),
        "1M".to_owned(),
    ];
    args.extend(query.args.iter().cloned());
    args.push("--".to_owned());
    args.push(query.pattern.clone());
    args.push(root.to_owned());
    args
}
