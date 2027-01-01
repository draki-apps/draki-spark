use super::triggers::*;

#[derive(Clone, Copy)]
pub(crate) struct GrepFlags {
    pub(crate) case_sensitive: bool,
    pub(crate) word: bool,
    pub(crate) regex: bool,
    pub(crate) ignored: bool,
}

pub(crate) fn compose_grep_query(
    keyword: &str,
    pill: &str,
    pattern: &str,
    flags: GrepFlags,
) -> String {
    let mut parts = vec![keyword.to_string()];
    if !pill.trim().is_empty() {
        parts.push(display_dir(pill));
    }
    parts.push(
        if flags.case_sensitive {
            "--case-sensitive"
        } else {
            "--ignore-case"
        }
        .to_string(),
    );
    if flags.word {
        parts.push("--word-regexp".to_string());
    }
    if !flags.regex {
        parts.push("--fixed-strings".to_string());
    }
    if flags.ignored {
        parts.push("--no-ignore".to_string());
        parts.push("--hidden".to_string());
    }
    if !pattern.trim().is_empty() {
        parts.push(pattern.trim().to_string());
    }
    parts.join(" ")
}

pub(crate) fn cycle_view_query(
    keyword: &str,
    argument: &str,
    modes: &[(String, String)],
    default_id: &str,
    delta: i32,
) -> String {
    if modes.is_empty() {
        return join_keyword(keyword, argument.trim());
    }
    let (current, filter) = split_view_argument(argument, modes, default_id);
    let index = modes.iter().position(|(id, _)| id == &current).unwrap_or(0);
    let next = (index as i32 + delta).rem_euclid(modes.len() as i32) as usize;
    compose_view_query(keyword, &modes[next].0, default_id, &filter)
}

pub(crate) fn compose_view_query(
    keyword: &str,
    mode_id: &str,
    default_id: &str,
    filter: &str,
) -> String {
    let visible = if mode_id == default_id {
        filter.trim().to_string()
    } else {
        let token = emitted_token(mode_id);
        if filter.trim().is_empty() {
            token
        } else {
            format!("{token} {}", filter.trim())
        }
    };
    join_keyword(keyword, &visible)
}

pub(crate) fn split_view_argument(
    argument: &str,
    modes: &[(String, String)],
    default_id: &str,
) -> (String, String) {
    let trimmed = argument.trim();
    if trimmed.is_empty() {
        return (default_id.to_string(), String::new());
    }
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .unwrap_or((trimmed, ""));
    for (id, _) in modes {
        if token_matches(id, head) {
            return (id.clone(), rest.trim().to_string());
        }
    }
    (default_id.to_string(), trimmed.to_string())
}

pub(crate) fn split_files_query(query: &str) -> (String, String) {
    let trimmed = query.trim();
    if let Some((head, rest)) = trimmed.split_once(char::is_whitespace)
        && looks_like_path(head)
    {
        return (trim_dir_token(head), rest.trim().to_string());
    }
    if !looks_like_path(trimmed) {
        return (String::new(), trimmed.to_string());
    }
    let normalized = normalize_slashes(trimmed);
    if normalized.ends_with('/') || normalized == "~" || normalized == "/" {
        return (trim_dir_token(&normalized), String::new());
    }
    if let Some(index) = normalized.rfind('/') {
        if index == 0 {
            return ("/".to_string(), normalized[1..].to_string());
        }
        return (
            trim_dir_token(&normalized[..index]),
            normalized[index + 1..].to_string(),
        );
    }
    (trim_dir_token(&normalized), String::new())
}

pub(crate) fn split_leading_path(argument: &str) -> Option<(String, String)> {
    let (head, rest) = argument.trim().split_once(char::is_whitespace)?;
    if !looks_like_path(head) {
        return None;
    }
    Some((trim_dir_token(head), rest.trim().to_string()))
}

pub(crate) fn files_query(dir: &str, filter: &str) -> String {
    let dir = trim_dir_token(dir);
    if filter.is_empty() {
        if dir.ends_with('/') {
            dir
        } else {
            format!("{dir}/")
        }
    } else if dir.ends_with('/') {
        format!("{dir}{filter}")
    } else {
        format!("{dir}/{filter}")
    }
}

pub(crate) fn display_dir(raw: &str) -> String {
    let trimmed = trim_dir_token(raw.trim());
    let shortened = spark_core::files::shorten_home_path(&trimmed);
    let shortened = trim_dir_token(&shortened);
    if shortened.is_empty() {
        trimmed
    } else {
        shortened
    }
}

fn looks_like_path(token: &str) -> bool {
    spark_core::files::is_path_browse_query(token)
}

fn normalize_slashes(token: &str) -> String {
    if spark_core::files::is_windows_drive_path(token) {
        token.replace('\\', "/")
    } else {
        token.to_string()
    }
}

fn trim_dir_token(token: &str) -> String {
    let normalized = normalize_slashes(token.trim());
    if normalized == "/" || normalized == "~" || normalized == "~/" {
        return if normalized.starts_with('~') {
            "~".to_string()
        } else {
            "/".to_string()
        };
    }
    let stripped = normalized.trim_end_matches('/');
    if stripped.len() == 2
        && stripped.as_bytes()[0].is_ascii_alphabetic()
        && stripped.as_bytes()[1] == b':'
    {
        return format!("{stripped}/");
    }
    stripped.to_string()
}

fn emitted_token(mode_id: &str) -> String {
    match mode_id {
        "memory" => "mem".to_string(),
        "contexts" => "ctx".to_string(),
        "namespaces" => "ns".to_string(),
        "port-forward" => "pf".to_string(),
        other => other.to_string(),
    }
}

fn token_matches(mode_id: &str, head: &str) -> bool {
    mode_aliases(mode_id)
        .iter()
        .any(|token| token.eq_ignore_ascii_case(head))
}

fn mode_aliases(mode_id: &str) -> &'static [&'static str] {
    match mode_id {
        "memory" => &["mem", "memory", "ram"],
        "cpu" => &["cpu"],
        "images" => &["images", "image", "img"],
        "containers" => &["ps", "containers"],
        "contexts" => &["ctx", "context", "contexts"],
        "namespaces" => &["ns", "namespace", "namespaces"],
        "port-forward" => &["pf", "port", "forward", "port-forward", "portforward"],
        "pods" => &["pod", "pods"],
        "search" => &["search"],
        "audit" => &["audit"],
        "matches" => &["matches"],
        _ => &[],
    }
}
