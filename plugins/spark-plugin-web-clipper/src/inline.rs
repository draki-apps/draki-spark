//! Inline Markdown rendering.

use super::markdown::Node;
use super::text::{
    attr, collapse_ws, decode_entities, escape_link_label, sanitize_markdown_href, sanitize_title,
};

const MAX_DOM_DEPTH: usize = 48;

pub(super) fn render_inlines(nodes: &[Node], depth: usize) -> String {
    let mut out = String::new();
    if depth > MAX_DOM_DEPTH {
        return out;
    }
    for node in nodes {
        match node {
            Node::Text(text) => append_inline(&mut out, text),
            Node::Element {
                name,
                attrs,
                children,
            } => append_inline_element(&mut out, name, attrs, children, depth),
        }
    }
    out
}

fn append_inline_element(
    out: &mut String,
    name: &str,
    attrs: &[(String, String)],
    children: &[Node],
    depth: usize,
) {
    match name {
        "br" => out.push_str("\n\n"),
        "code" => append_code(out, children),
        "a" => append_link(out, attrs, children, depth),
        "img" => append_image(out, attrs),
        "strong" | "b" => append_styled(out, "**", children, depth),
        "em" | "i" => append_styled(out, "*", children, depth),
        "del" | "s" => append_styled(out, "~~", children, depth),
        "th" | "td" => {
            let cell = render_inlines(children, depth + 1);
            let cell = cell.trim();
            if !cell.is_empty() {
                if !out.is_empty() && !out.ends_with(" | ") && !out.ends_with('\n') {
                    out.push_str(" | ");
                }
                out.push_str(cell);
            }
        }
        "pre" => out.push_str(&render_raw_text(children)),
        _ => out.push_str(&render_inlines(children, depth + 1)),
    }
}

fn append_styled(out: &mut String, marker: &str, children: &[Node], depth: usize) {
    let inner = render_inlines(children, depth + 1);
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        return;
    }
    if inner.starts_with(' ') && !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
        out.push(' ');
    }
    out.push_str(marker);
    out.push_str(trimmed);
    out.push_str(marker);
    if inner.ends_with(' ') {
        out.push(' ');
    }
}

pub(super) fn append_code(out: &mut String, children: &[Node]) {
    let inner = render_raw_text(children).replace('\n', " ");
    let inner = collapse_ws(inner.trim());
    if inner.is_empty() {
        return;
    }
    let fence = "`".repeat(max_backtick_run(&inner) + 1);
    out.push_str(&fence);
    if inner.starts_with('`') || inner.ends_with('`') {
        out.push(' ');
        out.push_str(&inner);
        out.push(' ');
    } else {
        out.push_str(&inner);
    }
    out.push_str(&fence);
}

pub(super) fn max_backtick_run(text: &str) -> usize {
    let mut best = 0_usize;
    let mut cur = 0_usize;
    for ch in text.chars() {
        if ch == '`' {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

pub(super) fn append_link(
    out: &mut String,
    attrs: &[(String, String)],
    children: &[Node],
    depth: usize,
) {
    let text = render_inlines(children, depth + 1);
    let text = text.trim();
    let Some(href) = attr(attrs, "href").and_then(sanitize_markdown_href) else {
        out.push_str(text);
        return;
    };
    let raw_label = if text.is_empty() { href.as_str() } else { text };
    let label = escape_link_label(raw_label);
    out.push('[');
    out.push_str(&label);
    out.push_str("](");
    out.push_str(&href);
    out.push(')');
}

fn append_image(out: &mut String, attrs: &[(String, String)]) {
    let alt = attr(attrs, "alt")
        .map(|a| sanitize_title(&decode_entities(a), 120))
        .unwrap_or_default();
    let src = attr(attrs, "src")
        .and_then(super::clean::clean_url)
        .and_then(|c| sanitize_markdown_href(&c.cleaned));
    if let Some(src) = src {
        out.push_str("![");
        out.push_str(&escape_link_label(&alt));
        out.push_str("](");
        out.push_str(&src);
        out.push(')');
    } else if !alt.is_empty() {
        out.push_str(&alt);
    }
}

pub(super) fn render_raw_text(nodes: &[Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(text) => out.push_str(&decode_entities(text)),
            Node::Element { children, .. } => out.push_str(&render_raw_text(children)),
        }
    }
    out
}

pub(super) fn render_text_fragment(text: &str) -> String {
    normalize_inline(text).trim().to_owned()
}

fn append_inline(out: &mut String, raw: &str) {
    let normalized = normalize_inline(raw);
    if normalized.is_empty() {
        return;
    }
    let text = if out.is_empty() || out.ends_with(' ') || out.ends_with('\n') || out.ends_with('[')
    {
        normalized.trim_start_matches(' ')
    } else {
        normalized.as_str()
    };
    if text.is_empty() {
        return;
    }
    out.push_str(text);
}

fn normalize_inline(raw: &str) -> String {
    let decoded = decode_entities(raw);
    let has_leading = decoded.chars().next().is_some_and(char::is_whitespace);
    let has_trailing = decoded.chars().next_back().is_some_and(char::is_whitespace);
    let collapsed = collapse_ws(&decoded);
    if collapsed.is_empty() {
        return if has_leading || has_trailing {
            " ".to_owned()
        } else {
            String::new()
        };
    }
    let mut out = String::new();
    if has_leading {
        out.push(' ');
    }
    out.push_str(&collapsed);
    if has_trailing {
        out.push(' ');
    }
    out
}

pub(super) fn push_paragraph(out: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    ensure_separated(out);
    out.push_str(text);
    out.push_str("\n\n");
}

pub(super) fn ensure_separated(out: &mut String) {
    if out.is_empty() {
        return;
    }
    if !out.ends_with('\n') {
        out.push_str("\n\n");
    } else if !out.ends_with("\n\n") {
        out.push('\n');
    }
}
