//! Regex- and whole-word-aware line matcher and multi-span windower for Live Grep previews.

use regex::RegexBuilder;

use super::super::types::PreviewGrepSpanSnapshot;

pub(in crate::runtime_bridge) const MAX_LINE_CHARS: usize = 60;
pub(in crate::runtime_bridge) const MATCH_LEFT_CONTEXT: usize = 12;

/// Live Grep matching flags mirrored from the launcher toggle pills and inline ripgrep flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrepMatchOptions {
    pub case_sensitive: bool,
    pub word: bool,
    pub regex: bool,
}

impl Default for GrepMatchOptions {
    fn default() -> Self {
        Self::new(false, false, true)
    }
}

impl GrepMatchOptions {
    pub const fn new(case_sensitive: bool, word: bool, regex: bool) -> Self {
        Self {
            case_sensitive,
            word,
            regex,
        }
    }
}

pub(super) struct CompiledGrepMatcher {
    regex: Option<regex::Regex>,
    syntax_fallback: bool,
}

pub(super) struct HighlightedGrepLine {
    pub before: String,
    pub matched: String,
    pub after: String,
    pub segments: Vec<PreviewGrepSpanSnapshot>,
}

pub(super) fn compile_grep_matcher(
    raw_needle: &str,
    base: GrepMatchOptions,
) -> CompiledGrepMatcher {
    let (pattern, opts) = resolve_inline_flags(raw_needle, base);
    if pattern.is_empty() {
        return CompiledGrepMatcher {
            regex: None,
            syntax_fallback: false,
        };
    }
    let core = if opts.regex {
        format!("(?:{pattern})")
    } else {
        regex::escape(&pattern)
    };
    if let Ok(compiled) = build_regex(&wrap_word(&core, opts.word), opts.case_sensitive) {
        return CompiledGrepMatcher {
            regex: Some(compiled),
            syntax_fallback: false,
        };
    }
    let fallback = opts.regex.then(|| {
        let escaped = wrap_word(&regex::escape(&pattern), opts.word);
        build_regex(&escaped, opts.case_sensitive).ok()
    });
    CompiledGrepMatcher {
        regex: fallback.flatten(),
        syntax_fallback: opts.regex,
    }
}

fn wrap_word(core: &str, word: bool) -> String {
    if word {
        format!(r"\b(?:{core})\b")
    } else {
        core.to_string()
    }
}

fn build_regex(expr: &str, case_sensitive: bool) -> Result<regex::Regex, regex::Error> {
    RegexBuilder::new(expr)
        .case_insensitive(!case_sensitive)
        .size_limit(1 << 20)
        .build()
}

pub(super) fn highlight_grep_line(
    line: &str,
    matcher: &CompiledGrepMatcher,
    preferred_col: Option<usize>,
    is_target_line: bool,
) -> HighlightedGrepLine {
    let mut spans = matcher
        .regex
        .as_ref()
        .map(|re| find_regex_char_spans(line, re))
        .unwrap_or_default();
    if spans.is_empty()
        && is_target_line
        && (matcher.regex.is_none() || matcher.syntax_fallback)
        && let Some(fallback) = preferred_col.and_then(|col| fallback_token_span(line, col))
    {
        spans.push(fallback);
    }
    let chars: Vec<char> = line.chars().collect();
    if spans.is_empty() {
        let plain = preserve_leading_spaces(&clip_plain(&chars));
        let segments = if plain.is_empty() {
            Vec::new()
        } else {
            vec![PreviewGrepSpanSnapshot {
                text: plain.clone(),
                is_match: false,
            }]
        };
        return HighlightedGrepLine {
            before: plain,
            matched: String::new(),
            after: String::new(),
            segments,
        };
    }
    let anchor_idx = preferred_col.map_or(0, |col| {
        spans
            .iter()
            .enumerate()
            .min_by_key(|(_, (s, _))| s.abs_diff(col))
            .map_or(0, |(i, _)| i)
    });
    let (anchor_start, anchor_end) = spans[anchor_idx];
    let (win_start, has_prefix) = if anchor_start > MATCH_LEFT_CONTEXT
        && (chars.len() > MAX_LINE_CHARS || anchor_end > MAX_LINE_CHARS)
    {
        (anchor_start.saturating_sub(MATCH_LEFT_CONTEXT), true)
    } else {
        (0, false)
    };
    let budget = MAX_LINE_CHARS.max(anchor_end.saturating_sub(anchor_start));
    let win_end = (win_start + budget).max(anchor_end).min(chars.len());
    let has_suffix = win_end < chars.len();

    let raw_before: String = std::iter::once(if has_prefix { "…" } else { "" })
        .flat_map(str::chars)
        .chain(chars[win_start..anchor_start.min(win_end)].iter().copied())
        .collect();
    let before = preserve_leading_spaces(&raw_before);
    let matched: String = chars[anchor_start.min(win_end)..anchor_end.min(win_end)]
        .iter()
        .collect();
    let mut after: String = chars[anchor_end.min(win_end)..win_end].iter().collect();
    if has_suffix {
        after.push('…');
    }
    let segments = build_segments(&chars, &spans, win_start, win_end, has_prefix, has_suffix);
    HighlightedGrepLine {
        before,
        matched,
        after,
        segments,
    }
}

fn build_segments(
    chars: &[char],
    spans: &[(usize, usize)],
    win_start: usize,
    win_end: usize,
    has_prefix: bool,
    has_suffix: bool,
) -> Vec<PreviewGrepSpanSnapshot> {
    let mut segments = Vec::new();
    let mut cursor = win_start;
    let mut prefix_pending = has_prefix;
    for &(start, end) in spans {
        let (cs, ce) = (start.max(win_start), end.min(win_end));
        if cs >= ce {
            continue;
        }
        if cs > cursor || prefix_pending {
            let mut plain = String::from(if prefix_pending { "…" } else { "" });
            prefix_pending = false;
            plain.extend(chars[cursor..cs].iter().copied());
            push_seg(&mut segments, plain, false);
        }
        push_seg(&mut segments, chars[cs..ce].iter().collect(), true);
        cursor = ce;
    }
    if cursor < win_end || prefix_pending || has_suffix {
        let mut tail = String::from(if prefix_pending { "…" } else { "" });
        tail.extend(chars[cursor..win_end].iter().copied());
        if has_suffix {
            tail.push('…');
        }
        push_seg(&mut segments, tail, false);
    }
    if let Some(first) = segments.first_mut() {
        first.text = preserve_leading_spaces(&first.text);
    }
    segments
}

fn push_seg(out: &mut Vec<PreviewGrepSpanSnapshot>, text: String, is_match: bool) {
    if text.is_empty() {
        return;
    }
    let text = if !is_match && text.bytes().all(|b| b == b' ') {
        "\u{00A0}".repeat(text.len())
    } else {
        text
    };
    out.push(PreviewGrepSpanSnapshot { text, is_match });
}

fn find_regex_char_spans(line: &str, re: &regex::Regex) -> Vec<(usize, usize)> {
    let mut offsets: Vec<usize> = line.char_indices().map(|(idx, _)| idx).collect();
    offsets.push(line.len());
    re.find_iter(line)
        .filter(|m| m.start() < m.end())
        .filter_map(|m| {
            Some((
                offsets.binary_search(&m.start()).ok()?,
                offsets.binary_search(&m.end()).ok()?,
            ))
        })
        .collect()
}

pub(super) fn preserve_leading_spaces(text: &str) -> String {
    let leading = text.bytes().take_while(|byte| *byte == b' ').count();
    if leading == 0 {
        return text.to_string();
    }
    format!("{}{}", "\u{00A0}".repeat(leading), &text[leading..])
}

fn clip_plain(chars: &[char]) -> String {
    if chars.len() <= MAX_LINE_CHARS {
        return chars.iter().collect();
    }
    let mut out: String = chars[..MAX_LINE_CHARS - 1].iter().collect();
    out.push('…');
    out
}

fn fallback_token_span(line: &str, col: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    if col >= chars.len() {
        return None;
    }
    let mut end = col + 1;
    while end < chars.len() && end - col < 32 && !chars[end].is_whitespace() {
        end += 1;
    }
    Some((col, end))
}

fn looks_like_grep_path(token: &str) -> bool {
    let bytes = token.as_bytes();
    token == "~"
        || token.starts_with("~/")
        || token.starts_with("~\\")
        || token.starts_with('/')
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\'))
}

fn resolve_inline_flags(raw: &str, mut opts: GrepMatchOptions) -> (String, GrepMatchOptions) {
    let trimmed = raw.trim();
    let first_word = trimmed.split_whitespace().next().unwrap_or("");
    if !trimmed.starts_with('-') && !looks_like_grep_path(first_word) {
        return (trimmed.to_string(), opts);
    }
    let Some(tokens) = tokenize_grep_input(trimmed) else {
        return (trimmed.to_string(), opts);
    };
    let (mut pos, mut idx, mut ended) = (Vec::new(), 0, false);
    while idx < tokens.len() {
        let tok = &tokens[idx];
        if ended {
            pos.push(tok.clone());
            idx += 1;
            continue;
        }
        if tok == "--" {
            ended = true;
            idx += 1;
            continue;
        }
        if let Some(long) = tok.strip_prefix("--") {
            let (name, val) = long.split_once('=').unwrap_or((long, ""));
            match name {
                "ignore-case" => opts.case_sensitive = false,
                "case-sensitive" => opts.case_sensitive = true,
                "fixed-strings" => opts.regex = false,
                "word-regexp" => opts.word = true,
                "no-ignore" | "hidden" => {}
                "type" | "glob" => {
                    if val.is_empty() {
                        idx += 1;
                        if idx >= tokens.len() {
                            return (trimmed.to_string(), opts);
                        }
                    }
                }
                _ => return (trimmed.to_string(), opts),
            }
        } else if let Some(cluster) = tok.strip_prefix('-')
            && tok != "-"
        {
            let chars: Vec<char> = cluster.chars().collect();
            for (i, ch) in chars.iter().copied().enumerate() {
                match ch {
                    'i' => opts.case_sensitive = false,
                    's' => opts.case_sensitive = true,
                    'F' => opts.regex = false,
                    'w' => opts.word = true,
                    't' | 'g' => {
                        if i + 1 == chars.len() {
                            idx += 1;
                            if idx >= tokens.len() {
                                return (trimmed.to_string(), opts);
                            }
                        }
                        break;
                    }
                    _ => return (trimmed.to_string(), opts),
                }
            }
        } else {
            pos.push(tok.clone());
        }
        idx += 1;
    }
    if pos.len() >= 2 && looks_like_grep_path(&pos[0]) {
        pos.remove(0);
    }
    let pattern = pos.join(" ");
    if pattern.trim().is_empty() {
        (trimmed.to_string(), opts)
    } else {
        (pattern, opts)
    }
}

fn tokenize_grep_input(input: &str) -> Option<Vec<String>> {
    let (mut tokens, mut buf, mut chars) = (Vec::new(), String::new(), input.chars());
    let (mut in_tok, mut quote) = (false, None);
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == '\\' && q == '"' {
                let esc = chars.next()?;
                if !matches!(esc, '"' | '\\') {
                    buf.push('\\');
                }
                buf.push(esc);
            } else if ch == q {
                quote = None;
            } else {
                buf.push(ch);
            }
            in_tok = true;
        } else if ch == '\\' {
            let esc = chars.next()?;
            if !esc.is_whitespace() && !matches!(esc, '"' | '\'' | '\\') {
                buf.push('\\');
            }
            buf.push(esc);
            in_tok = true;
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            in_tok = true;
        } else if ch.is_whitespace() {
            if in_tok {
                tokens.push(std::mem::take(&mut buf));
                in_tok = false;
            }
        } else {
            buf.push(ch);
            in_tok = true;
        }
    }
    if quote.is_some() {
        return None;
    }
    if in_tok {
        tokens.push(buf);
    }
    Some(tokens)
}
