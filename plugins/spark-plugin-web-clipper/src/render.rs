//! Block-level Markdown rendering.

use super::inline::{
    append_code, append_link, ensure_separated, max_backtick_run, push_paragraph, render_inlines,
    render_raw_text, render_text_fragment,
};
use super::markdown::Node;
use super::text::{contains_block, finalize_markdown, heading_level};

const MAX_DOM_DEPTH: usize = 48;

pub(super) fn render_blocks(nodes: &[super::markdown::Node]) -> String {
    let mut out = String::new();
    for node in nodes {
        render_block(node, &mut out, 0);
    }
    finalize_markdown(&out)
}

fn render_block(node: &Node, out: &mut String, depth: usize) {
    if depth > MAX_DOM_DEPTH {
        return;
    }
    match node {
        Node::Text(text) => push_paragraph(out, &render_text_fragment(text)),
        Node::Element {
            name,
            attrs,
            children,
        } => render_element(name, attrs, children, out, depth),
    }
}

fn render_element(
    name: &str,
    attrs: &[(String, String)],
    children: &[Node],
    out: &mut String,
    depth: usize,
) {
    if let Some(level) = heading_level(name) {
        let inner = render_inlines(children, depth + 1);
        let inner = inner.trim();
        if !inner.is_empty() {
            push_paragraph(out, &format!("{} {inner}", "#".repeat(level)));
        }
        return;
    }
    match name {
        "p" | "div" | "section" | "article" | "main" | "header" | "figure" | "hgroup" => {
            if contains_block(children) {
                for child in children {
                    render_block(child, out, depth + 1);
                }
            } else {
                push_paragraph(out, &render_inlines(children, depth + 1));
            }
        }
        "ul" => render_list(children, out, depth, false),
        "ol" => render_list(children, out, depth, true),
        "li" => {
            let text = list_item_text(children, depth);
            if !text.is_empty() {
                ensure_separated(out);
                out.push_str("- ");
                out.push_str(&text);
                out.push_str("\n\n");
            }
        }
        "table" | "thead" | "tbody" => {
            for child in children {
                render_block(child, out, depth + 1);
            }
        }
        "tr" => render_table_row(children, out, depth),
        "pre" => render_pre(children, out),
        "blockquote" => render_quote(children, out, depth),
        "br" | "hr" => {
            ensure_separated(out);
            if name == "hr" {
                out.push_str("---\n\n");
            }
        }
        "code" => {
            let mut inline = String::new();
            append_code(&mut inline, children);
            push_paragraph(out, &inline);
        }
        "a" => {
            let mut inline = String::new();
            append_link(&mut inline, attrs, children, depth);
            push_paragraph(out, &inline);
        }
        _ => {
            if contains_block(children) {
                for child in children {
                    render_block(child, out, depth + 1);
                }
            } else {
                push_paragraph(out, &render_inlines(children, depth + 1));
            }
        }
    }
}

fn render_table_row(children: &[Node], out: &mut String, depth: usize) {
    let mut cells = Vec::new();
    for child in children {
        if let Node::Element { name, children, .. } = child
            && matches!(name.as_str(), "th" | "td")
        {
            let cell = render_inlines(children, depth + 1).trim().to_owned();
            if !cell.is_empty() {
                cells.push(cell);
            }
        }
    }
    if cells.is_empty() {
        return;
    }
    push_paragraph(out, &cells.join(" | "));
}

fn render_list(children: &[Node], out: &mut String, depth: usize, ordered: bool) {
    let mut items = Vec::new();
    for child in children {
        if let Node::Element { name, children, .. } = child
            && name == "li"
        {
            let text = list_item_text(children, depth);
            if !text.is_empty() {
                items.push(text);
            }
        }
    }
    if items.is_empty() {
        return;
    }
    ensure_separated(out);
    for (idx, item) in items.iter().enumerate() {
        if ordered {
            out.push_str(&format!("{}. ", idx + 1));
        } else {
            out.push_str("- ");
        }
        out.push_str(item);
        out.push('\n');
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
}

fn list_item_text(children: &[Node], depth: usize) -> String {
    if contains_block(children) {
        let mut buf = String::new();
        for child in children {
            render_block(child, &mut buf, depth + 1);
        }
        buf.trim()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        render_inlines(children, depth + 1).trim().to_owned()
    }
}

fn render_pre(children: &[Node], out: &mut String) {
    let raw = render_raw_text(children);
    let raw = raw.trim_matches('\n');
    let fence = "`".repeat(max_backtick_run(raw).max(2) + 1);
    ensure_separated(out);
    out.push_str(&fence);
    out.push('\n');
    out.push_str(raw);
    if !raw.is_empty() && !raw.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&fence);
    out.push_str("\n\n");
}

fn render_quote(children: &[Node], out: &mut String, depth: usize) {
    let inner = if contains_block(children) {
        let mut buf = String::new();
        for child in children {
            render_block(child, &mut buf, depth + 1);
        }
        finalize_markdown(&buf)
    } else {
        render_inlines(children, depth + 1).trim().to_owned()
    };
    if inner.is_empty() {
        return;
    }
    ensure_separated(out);
    for line in inner.lines() {
        let line = line.trim();
        if line.is_empty() {
            out.push_str(">\n");
        } else {
            out.push_str("> ");
            out.push_str(line);
            out.push('\n');
        }
    }
    if !out.ends_with("\n\n") {
        out.push('\n');
    }
}
