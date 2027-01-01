//! HTML to Markdown for the active browser page.

use super::clean::clean_url;
use super::scan::{is_dropped, is_void};
use super::text::{collapse_ws, decode_entities};

const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;

pub fn html_to_markdown(html: &str, title: Option<&str>, url: Option<&str>) -> String {
    let body = super::render::render_blocks(&parse_fragment(html));
    let mut header = String::new();
    if let Some(title) = title.map(str::trim).filter(|value| !value.is_empty()) {
        header.push_str("# ");
        header.push_str(&collapse_ws(title));
        header.push_str("\n\n");
    }
    if let Some(source) = url.and_then(source_url) {
        header.push_str("> Source: ");
        header.push_str(&source);
        header.push_str("\n\n");
    }
    if header.is_empty() {
        body
    } else if body.is_empty() {
        header.trim_end().to_owned()
    } else {
        let mut out = header;
        out.push_str(&body);
        out
    }
}

fn source_url(url: &str) -> Option<String> {
    clean_url(url).map(|result| result.cleaned)
}

pub(super) fn cap_html(html: &str) -> &str {
    if html.len() <= MAX_HTML_BYTES {
        return html;
    }
    let mut end = MAX_HTML_BYTES;
    while end > 0 && !html.is_char_boundary(end) {
        end -= 1;
    }
    &html[..end]
}

pub(super) fn extract_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let lower_after = &lower[start..];
    let gt = lower_after.find('>')?;
    if lower_after[..gt].contains('/') {
        return None;
    }
    let content = &html[start + gt + 1..];
    let lower_content = &lower_after[gt + 1..];
    let end = lower_content.find("</title>")?;
    let text = collapse_ws(&decode_entities(&content[..end]));
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[derive(Debug)]
pub enum Node {
    Text(String),
    Element {
        name: String,
        attrs: Vec<(String, String)>,
        children: Vec<Node>,
    },
}

pub(super) enum RawTag {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    End(String),
}

pub(super) struct OpenElement {
    pub(super) name: String,
    pub(super) attrs: Vec<(String, String)>,
    pub(super) children: Vec<Node>,
}

pub(super) fn parse_fragment(html: &str) -> Vec<Node> {
    let mut roots = Vec::new();
    let mut stack: Vec<OpenElement> = Vec::new();
    let mut skip_name: Option<String> = None;
    let mut skip_depth = 0_usize;
    let mut rest = html;
    while !rest.is_empty() {
        if rest.starts_with("<!--") {
            match rest.find("-->") {
                Some(index) => {
                    rest = &rest[index + 3..];
                    continue;
                }
                None => break,
            }
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            match rest.find('>') {
                Some(index) => {
                    rest = &rest[index + 1..];
                    continue;
                }
                None => break,
            }
        }
        if rest.starts_with('<') {
            if let Some((tag, next)) = super::scan::parse_tag(rest) {
                apply_tag(tag, &mut roots, &mut stack, &mut skip_name, &mut skip_depth);
                rest = &rest[next..];
                continue;
            }
            if skip_depth == 0 {
                push_text("<", &mut roots, &mut stack);
            }
            rest = &rest[1..];
            continue;
        }
        let end = rest.find('<').unwrap_or(rest.len());
        if skip_depth == 0 {
            push_text(&rest[..end], &mut roots, &mut stack);
        }
        rest = &rest[end..];
    }
    while let Some(open) = stack.pop() {
        push_node(element_node(open), &mut roots, &mut stack);
    }
    roots
}

fn apply_tag(
    tag: RawTag,
    roots: &mut Vec<Node>,
    stack: &mut Vec<OpenElement>,
    skip_name: &mut Option<String>,
    skip_depth: &mut usize,
) {
    match tag {
        RawTag::End(name) => {
            if *skip_depth > 0 {
                if skip_name.as_deref() == Some(name.as_str()) {
                    *skip_depth -= 1;
                    if *skip_depth == 0 {
                        *skip_name = None;
                    }
                }
                return;
            }
            close_until(&name, roots, stack);
        }
        RawTag::Start {
            name,
            attrs,
            self_closing,
        } => {
            if *skip_depth > 0 {
                if skip_name.as_deref() == Some(name.as_str()) {
                    *skip_depth += 1;
                }
                return;
            }
            let void = self_closing || is_void(&name);
            if is_dropped(&name) {
                if !void {
                    *skip_depth = 1;
                    *skip_name = Some(name);
                }
                return;
            }
            if void {
                push_node(
                    Node::Element {
                        name,
                        attrs,
                        children: Vec::new(),
                    },
                    roots,
                    stack,
                );
            } else {
                stack.push(OpenElement {
                    name,
                    attrs,
                    children: Vec::new(),
                });
            }
        }
    }
}

fn close_until(name: &str, roots: &mut Vec<Node>, stack: &mut Vec<OpenElement>) {
    let Some(pos) = stack.iter().rposition(|element| element.name == name) else {
        return;
    };
    while stack.len() > pos {
        let Some(open) = stack.pop() else {
            break;
        };
        push_node(element_node(open), roots, stack);
    }
}

fn element_node(open: OpenElement) -> Node {
    Node::Element {
        name: open.name,
        attrs: open.attrs,
        children: open.children,
    }
}

fn push_text(text: &str, roots: &mut Vec<Node>, stack: &mut [OpenElement]) {
    if text.is_empty() {
        return;
    }
    push_node(Node::Text(text.to_owned()), roots, stack);
}

fn push_node(node: Node, roots: &mut Vec<Node>, stack: &mut [OpenElement]) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else {
        roots.push(node);
    }
}
