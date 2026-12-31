//! Ripgrep file-content search for the current Finder directory.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "live-grep",
    name: "Live Grep",
    description: "Search file contents in the current directory with ripgrep",
    trigger: "rg",
    icon_key: "search",
    accent_hex: "#F97316",
    category: "Developer",
    placeholder: "Search file contents (supports -t rs, -i, ...)",
    debounce_ms: 140,
};

const READ_CAP_FLOOR: usize = 20;
const SEARCH_TIMEOUT: Duration = Duration::from_secs(8);

#[cfg(test)]
#[derive(Debug, Clone)]
enum BinaryOverride {
    Missing,
    Path(PathBuf),
}

#[derive(Default)]
pub(crate) struct LiveGrepPlugin {
    root: Mutex<Option<PathBuf>>,
    #[cfg(test)]
    binary_override: Mutex<Option<BinaryOverride>>,
}

impl LiveGrepPlugin {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn set_grep_root(&self, root: Option<PathBuf>) {
        *util::lock(&self.root) = root;
    }

    pub(crate) fn grep_root(&self) -> PathBuf {
        if let Some(root) = util::lock(&self.root).clone() {
            return root;
        }
        default_grep_root()
    }

    #[cfg(test)]
    fn force_missing_binary(&self) {
        *util::lock(&self.binary_override) = Some(BinaryOverride::Missing);
    }

    #[cfg(test)]
    fn use_binary(&self, path: PathBuf) {
        *util::lock(&self.binary_override) = Some(BinaryOverride::Path(path));
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let triggered = util::normalized_trigger(ctx)
            .is_some_and(|trigger| trigger.eq_ignore_ascii_case(META.trigger));
        if !triggered {
            return Vec::new();
        }
        let text = util::search_text(ctx);
        if text.is_empty() {
            return vec![usage_hint()];
        }
        let query = match parse_grep_args(text) {
            Ok(query) => query,
            Err(reject) => {
                return vec![hint_item(
                    "live-grep:hint:reject",
                    &reject.title,
                    &reject.subtitle,
                )];
            }
        };
        let root = self.grep_root();
        if !root.is_dir() {
            return vec![hint_item(
                "live-grep:hint:root",
                "Search root is not a directory",
                &root.display().to_string(),
            )];
        }
        let Some(binary) = self.resolve_binary() else {
            return vec![missing_rg_item()];
        };
        search_with_rg(
            &binary,
            &query,
            &root,
            ctx.limit.max(READ_CAP_FLOOR),
            cancel,
        )
        .await
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        _payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        anyhow::bail!("unsupported live grep action `{action_id}`")
    }

    fn resolve_binary(&self) -> Option<PathBuf> {
        #[cfg(test)]
        {
            match util::lock(&self.binary_override).clone() {
                Some(BinaryOverride::Missing) => return None,
                Some(BinaryOverride::Path(path)) => return Some(path),
                None => {}
            }
        }
        util::find_executable(&["rg"], &[], &[])
    }
}

impl BuiltinPlugin for LiveGrepPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

fn default_grep_root() -> PathBuf {
    if let Ok(cwd) = std::env::current_dir()
        && cwd.is_dir()
    {
        return cwd;
    }
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GrepQuery {
    pub pattern: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GrepReject {
    pub title: String,
    pub subtitle: String,
}

pub(crate) fn parse_grep_args(input: &str) -> Result<GrepQuery, GrepReject> {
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
    let pattern = positionals.join(" ");
    if pattern.trim().is_empty() {
        return Err(GrepReject {
            title: "Enter a search pattern".to_owned(),
            subtitle: "Flags are optional, for example -t rust -i TODO".to_owned(),
        });
    }
    Ok(GrepQuery { pattern, args })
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
        "ignore-case" | "case-sensitive" | "fixed-strings" | "word-regexp" => {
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
        subtitle: format!("`{flag}` is not supported; use -t, -g, -i, -s, -F, or -w"),
    }
}

fn missing_value(name: &str) -> GrepReject {
    GrepReject {
        title: "Missing flag value".to_owned(),
        subtitle: format!("`{name}` needs a value"),
    }
}

fn tokenize(input: &str) -> Result<Vec<String>, String> {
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

pub(crate) fn rg_command_args(query: &GrepQuery, root: &Path) -> Vec<String> {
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
    args.push(root.display().to_string());
    args
}

async fn search_with_rg(
    binary: &Path,
    query: &GrepQuery,
    root: &Path,
    cap: usize,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    if cancel.is_cancelled() {
        return Vec::new();
    }
    let mut command = tokio::process::Command::new(binary);
    command
        .args(rg_command_args(query, root))
        .current_dir(root)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return vec![missing_rg_item()],
        Err(err) => {
            return vec![hint_item(
                "live-grep:hint:spawn",
                "Could not run ripgrep",
                &util::truncate_chars(&err.to_string(), 180),
            )];
        }
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill().await;
        return vec![hint_item(
            "live-grep:hint:spawn",
            "Could not run ripgrep",
            "ripgrep did not provide stdout",
        )];
    };
    let stderr_pipe = child.stderr.take();
    let stdout_file = match std_pipe_file(stdout) {
        Ok(file) => file,
        Err(err) => {
            let _ = child.kill().await;
            return vec![hint_item(
                "live-grep:hint:spawn",
                "Could not run ripgrep",
                &util::truncate_chars(&err.to_string(), 180),
            )];
        }
    };
    let root_buf = root.to_path_buf();
    let reader =
        tokio::task::spawn_blocking(move || read_stdout_matches(stdout_file, root_buf, cap));
    let joined = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            return Vec::new();
        }
        _ = tokio::time::sleep(SEARCH_TIMEOUT) => {
            let _ = child.kill().await;
            return vec![hint_item(
                "live-grep:hint:timeout",
                "ripgrep timed out",
                "The search was stopped before it finished",
            )];
        }
        joined = reader => joined,
    };
    let matches = match joined {
        Ok(matches) => matches,
        Err(_) => {
            let _ = child.kill().await;
            return vec![hint_item(
                "live-grep:hint:error",
                "ripgrep failed",
                "The search task stopped unexpectedly",
            )];
        }
    };
    if matches.len() >= cap {
        let _ = child.kill().await;
        return matches;
    }
    let status = child.wait().await.ok();
    if !matches.is_empty() {
        return matches;
    }
    let code = status.as_ref().and_then(|status| status.code());
    if matches!(code, Some(0) | Some(1)) {
        return vec![hint_item(
            "live-grep:hint:empty",
            "No matches",
            "Nothing in this folder matched",
        )];
    }
    let detail = match stderr_pipe.and_then(|pipe| std_pipe_file(pipe).ok()) {
        Some(file) => tokio::task::spawn_blocking(move || read_limited_text(file))
            .await
            .unwrap_or_default(),
        None => String::new(),
    };
    let detail = if detail.trim().is_empty() {
        "ripgrep exited with an error".to_owned()
    } else {
        util::truncate_chars(detail.trim(), 180)
    };
    vec![hint_item("live-grep:hint:error", "ripgrep failed", &detail)]
}

fn read_stdout_matches(file: std::fs::File, root: PathBuf, cap: usize) -> Vec<SearchItem> {
    let reader = std::io::BufReader::new(file);
    let mut matches = Vec::new();
    for line in std::io::BufRead::lines(reader) {
        let Ok(line) = line else {
            break;
        };
        if let Some(parsed) = parse_vimgrep(&line) {
            matches.push(match_item(&parsed, &root, matches.len()));
            if matches.len() >= cap {
                break;
            }
        }
    }
    matches
}

fn read_limited_text(file: std::fs::File) -> String {
    let mut reader = std::io::BufReader::new(file);
    let mut buf = String::new();
    let mut chunk = [0u8; 1024];
    while buf.len() < 2048 {
        match std::io::Read::read(&mut reader, &mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => buf.push_str(&String::from_utf8_lossy(&chunk[..count])),
        }
    }
    buf
}

fn std_pipe_file(pipe: impl StdPipe) -> std::io::Result<std::fs::File> {
    pipe.into_file()
}

trait StdPipe {
    fn into_file(self) -> std::io::Result<std::fs::File>;
}

impl StdPipe for tokio::process::ChildStdout {
    fn into_file(self) -> std::io::Result<std::fs::File> {
        #[cfg(unix)]
        {
            Ok(std::fs::File::from(self.into_owned_fd()?))
        }
        #[cfg(windows)]
        {
            Ok(std::fs::File::from(self.into_owned_handle()?))
        }
    }
}

impl StdPipe for tokio::process::ChildStderr {
    fn into_file(self) -> std::io::Result<std::fs::File> {
        #[cfg(unix)]
        {
            Ok(std::fs::File::from(self.into_owned_fd()?))
        }
        #[cfg(windows)]
        {
            Ok(std::fs::File::from(self.into_owned_handle()?))
        }
    }
}

struct VimMatch {
    path: PathBuf,
    line: u32,
    column: u32,
    text: String,
}

fn parse_vimgrep(line: &str) -> Option<VimMatch> {
    let bytes = line.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        if bytes[start] != b':' {
            start += 1;
            continue;
        }
        let after = &line[start + 1..];
        let Some((line_no, rest)) = take_u32(after) else {
            start += 1;
            continue;
        };
        if !rest.starts_with(':') {
            start += 1;
            continue;
        }
        let Some((column, rest)) = take_u32(&rest[1..]) else {
            start += 1;
            continue;
        };
        if !rest.starts_with(':') || line_no == 0 {
            start += 1;
            continue;
        }
        let path = &line[..start];
        if path.is_empty() {
            start += 1;
            continue;
        }
        return Some(VimMatch {
            path: PathBuf::from(path),
            line: line_no,
            column,
            text: rest[1..].to_owned(),
        });
    }
    None
}

fn take_u32(text: &str) -> Option<(u32, &str)> {
    let digits: String = text.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 9 {
        return None;
    }
    let value = digits.parse::<u32>().ok()?;
    Some((value, &text[digits.len()..]))
}

fn match_item(parsed: &VimMatch, root: &Path, index: usize) -> SearchItem {
    let absolute = if parsed.path.is_absolute() {
        parsed.path.clone()
    } else {
        root.join(&parsed.path)
    };
    let abs = absolute.display().to_string();
    let file_name = absolute
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| abs.clone());
    let relative = display_relative(root, &absolute);
    let body = util::truncate_chars(parsed.text.trim(), 180);
    let preview = util::truncate_chars(
        &format!("{relative}:{}:{}\n{body}", parsed.line, parsed.column),
        240,
    );
    let copy = format!("{abs}:{}", parsed.line);
    util::draft_item(ItemDraft {
        id: format!("live-grep:{abs}:{}:{}", parsed.line, parsed.column),
        title: format!("{file_name}:{}", parsed.line),
        subtitle: format!("{relative} · {body}"),
        kind: ItemKind::File,
        icon_key: "search".to_owned(),
        path: Some(abs.clone()),
        preview_text: Some(preview),
        badge: Some(format!(":{}", parsed.line)),
        score: 10_000 - index as i64,
        primary: ItemAction::OpenPath { path: abs.clone() },
        secondary: vec![
            util::named(
                "copy-line",
                "Copy file:line",
                "⇧⌘C",
                ItemAction::CopyText { text: copy },
            ),
            util::named(
                "reveal",
                "Reveal in Finder",
                "⌘R",
                ItemAction::RevealInFinder { path: abs },
            ),
        ],
    })
}

fn display_relative(root: &Path, path: &Path) -> String {
    if let Ok(relative) = path.strip_prefix(root)
        && !relative.as_os_str().is_empty()
    {
        return relative.display().to_string();
    }
    if let Ok(canonical_root) = root.canonicalize()
        && let Ok(relative) = path.strip_prefix(&canonical_root)
        && !relative.as_os_str().is_empty()
    {
        return relative.display().to_string();
    }
    util::shorten_path(path)
}

fn missing_rg_item() -> SearchItem {
    hint_item(
        "live-grep:hint:missing",
        "ripgrep (rg) is not installed",
        "Install ripgrep to search file contents",
    )
}

fn usage_hint() -> SearchItem {
    let query = format!("{} ", META.trigger);
    util::draft_item(ItemDraft {
        id: "live-grep:hint:usage".to_owned(),
        title: "Search file contents".to_owned(),
        subtitle: "Try -t rust -i TODO, or -g '*.rs' -F needle".to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "search".to_owned(),
        path: None,
        preview_text: None,
        badge: Some(query.clone()),
        score: 1,
        primary: ItemAction::CompleteQuery { query },
        secondary: Vec::new(),
    })
}

fn hint_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "search".to_owned(),
        path: None,
        preview_text: None,
        badge: Some("rg".to_owned()),
        score: 1,
        primary: ItemAction::CopyText {
            text: title.to_owned(),
        },
        secondary: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                "rg".to_owned()
            } else {
                format!("rg {terms}")
            },
            trigger: Some("rg".to_owned()),
            terms: terms.to_owned(),
            limit: 20,
        }
    }

    #[test]
    fn parses_quotes_and_safe_flags_without_a_shell() {
        let query = parse_grep_args(r#"-i -t rs "foo bar" baz"#).unwrap();
        assert_eq!(query.pattern, "foo bar baz");
        assert_eq!(query.args, vec!["--ignore-case", "--type", "rs"]);

        let query = parse_grep_args(r#"--type=rust -g '*.rs' -F needle"#).unwrap();
        assert_eq!(query.pattern, "needle");
        assert_eq!(
            query.args,
            vec!["--type", "rust", "--glob", "*.rs", "--fixed-strings",]
        );

        let query = parse_grep_args(r#"-itrs -w -- --pre"#).unwrap();
        assert_eq!(query.pattern, "--pre");
        assert_eq!(
            query.args,
            vec!["--ignore-case", "--type", "rs", "--word-regexp"]
        );

        let query = parse_grep_args(r#"foo\ bar -s --case-sensitive"#).unwrap();
        assert_eq!(query.pattern, "foo bar");
        assert_eq!(query.args, vec!["--case-sensitive", "--case-sensitive"]);

        let injected = parse_grep_args(r#"'$(touch pwned); rm -rf /'"#).unwrap();
        assert_eq!(injected.pattern, "$(touch pwned); rm -rf /");
        let argv = rg_command_args(&injected, Path::new("/tmp/project"));
        assert_eq!(
            &argv[..8],
            [
                "--vimgrep",
                "--no-heading",
                "--color",
                "never",
                "--max-count",
                "5",
                "--max-filesize",
                "1M",
            ]
        );
        assert_eq!(argv[argv.len() - 2], injected.pattern);
        assert_eq!(argv.last().map(String::as_str), Some("/tmp/project"));
        assert!(
            !argv
                .iter()
                .any(|arg| arg == "sh" || arg == "-c" || arg == "--pre")
        );
    }

    #[test]
    fn rejects_dangerous_and_unknown_flags() {
        for sample in [
            "--pre cat",
            "--pre=cat",
            "--hostname-bin id",
            "--pre-glob *.txt",
            "--glob-file globs",
            "--config cfg",
            "--files",
            "-f names.txt",
        ] {
            let err = parse_grep_args(sample).unwrap_err();
            assert_eq!(err.title, "Flag not allowed", "{sample}");
            assert!(
                err.subtitle.contains("blocked"),
                "{sample}: {}",
                err.subtitle
            );
        }
        let err = parse_grep_args("--json needle").unwrap_err();
        assert_eq!(err.title, "Unsupported flag");
        let err = parse_grep_args("\"unterminated").unwrap_err();
        assert!(err.subtitle.contains("Unclosed quote"));
        let err = parse_grep_args("-i").unwrap_err();
        assert_eq!(err.title, "Enter a search pattern");
        let err = parse_grep_args("-t").unwrap_err();
        assert_eq!(err.title, "Missing flag value");
    }

    #[test]
    fn parses_vimgrep_paths_with_spaces() {
        let parsed = parse_vimgrep("/tmp/my file.rs:4:2:hello world").unwrap();
        assert_eq!(parsed.path, PathBuf::from("/tmp/my file.rs"));
        assert_eq!(parsed.line, 4);
        assert_eq!(parsed.column, 2);
        assert_eq!(parsed.text, "hello world");
        let item = match_item(&parsed, Path::new("/tmp"), 0);
        assert_eq!(item.title, "my file.rs:4");
        assert_eq!(item.badge.as_deref(), Some(":4"));
        assert_eq!(item.path.as_deref(), Some("/tmp/my file.rs"));
        assert!(item.subtitle.contains("my file.rs"));
        assert!(item.subtitle.contains("hello world"));
        assert!(matches!(item.primary_action, ItemAction::OpenPath { .. }));
        assert_eq!(item.secondary_actions.len(), 2);
        assert_eq!(item.secondary_actions[0].label, "Copy file:line");
        assert_eq!(item.secondary_actions[1].label, "Reveal in Finder");
        assert!(matches!(
            &item.secondary_actions[0].action,
            ItemAction::CopyText { text } if text == "/tmp/my file.rs:4"
        ));
    }

    #[tokio::test]
    async fn empty_query_completes_the_trigger() {
        let plugin = LiveGrepPlugin::new();
        let items = plugin.run_query(&ctx(""), &CancellationToken::new()).await;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "live-grep:hint:usage");
        assert!(matches!(
            &items[0].primary_action,
            ItemAction::CompleteQuery { query } if query == "rg "
        ));
    }

    #[tokio::test]
    async fn missing_binary_and_dangerous_flags_do_not_spawn() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("pwned");
        let script = dir.path().join("fake-rg");
        std::fs::write(&script, "#!/bin/sh\ntouch ./pwned\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let plugin = LiveGrepPlugin::new();
        plugin.set_grep_root(Some(dir.path().to_path_buf()));
        plugin.use_binary(script);
        let items = plugin
            .run_query(&ctx("--pre id"), &CancellationToken::new())
            .await;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Flag not allowed");
        assert!(items[0].subtitle.contains("--pre"));
        assert!(!marker.exists());

        plugin.force_missing_binary();
        let items = plugin
            .run_query(&ctx("needle"), &CancellationToken::new())
            .await;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "ripgrep (rg) is not installed");
        assert!(!marker.exists());
    }

    #[tokio::test]
    async fn pre_cancelled_query_returns_empty_quickly() {
        let plugin = LiveGrepPlugin::new();
        plugin.set_grep_root(Some(PathBuf::from("/")));
        let cancel = CancellationToken::new();
        cancel.cancel();
        let started = std::time::Instant::now();
        let items = plugin.run_query(&ctx("a"), &cancel).await;
        assert!(items.is_empty());
        assert!(started.elapsed() < Duration::from_millis(250));
    }

    #[tokio::test]
    async fn searches_a_directory_and_stops_around_twenty_matches() {
        let rg = util::find_executable(&["rg"], &[], &[])
            .expect("ripgrep is required for the live grep integration test");
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hello.rs"), "fn spark_marker() {}\n").unwrap();
        std::fs::write(dir.path().join("skip.txt"), "spark_marker\nfooXbar\n").unwrap();
        std::fs::write(dir.path().join("literal.txt"), "foo.bar\n").unwrap();
        std::fs::write(dir.path().join("case.txt"), "SparkMarker\n").unwrap();

        let plugin = LiveGrepPlugin::new();
        plugin.set_grep_root(Some(dir.path().to_path_buf()));
        plugin.use_binary(rg.clone());

        let items = plugin
            .run_query(&ctx("-t rust -F spark_marker"), &CancellationToken::new())
            .await;
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(items[0].title, "hello.rs:1");
        assert_eq!(items[0].badge.as_deref(), Some(":1"));
        let path = items[0].path.clone().unwrap();
        assert!(path.ends_with("hello.rs"), "{path}");
        assert!(std::path::Path::new(&path).is_absolute());
        assert!(items[0].subtitle.contains("hello.rs"));
        assert!(items[0].subtitle.contains("spark_marker"));
        assert!(
            items[0]
                .preview_text
                .as_ref()
                .unwrap()
                .contains("hello.rs:1")
        );
        assert!(matches!(
            items[0].primary_action,
            ItemAction::OpenPath { .. }
        ));
        assert!(
            items[0]
                .secondary_actions
                .iter()
                .any(|action| action.label == "Copy file:line")
        );
        assert!(
            items[0]
                .secondary_actions
                .iter()
                .any(|action| action.label == "Reveal in Finder")
        );

        let literals = plugin
            .run_query(&ctx("-F -g '*.txt' foo.bar"), &CancellationToken::new())
            .await;
        assert_eq!(literals.len(), 1, "{literals:?}");
        assert!(literals[0].title.starts_with("literal.txt:"));

        let ignored = plugin
            .run_query(
                &ctx("-i -F -g 'case.txt' sparkmarker"),
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(ignored.len(), 1, "{ignored:?}");
        assert!(ignored[0].title.starts_with("case.txt:"));

        for index in 0..30 {
            std::fs::write(
                dir.path().join(format!("early-{index:02}.txt")),
                "UNIQUE_NEEDLE_EARLY\n",
            )
            .unwrap();
        }
        let mut wide = ctx("-F -g 'early-*.txt' UNIQUE_NEEDLE_EARLY");
        wide.limit = 20;
        let early = plugin.run_query(&wide, &CancellationToken::new()).await;
        assert_eq!(
            early.len(),
            20,
            "expected the read cap, got {}",
            early.len()
        );
        assert!(
            early
                .iter()
                .all(|item| item.path.as_ref().unwrap().contains("early-"))
        );

        let err = plugin
            .run_execute("open", "", &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unsupported live grep action"));
        let _ = rg;
    }
}
