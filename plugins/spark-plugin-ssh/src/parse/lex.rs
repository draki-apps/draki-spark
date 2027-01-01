pub(super) fn logical_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut pending = String::new();
    for raw in text.split('\n') {
        let raw = raw.trim_end_matches('\r');
        let trimmed = raw.trim_end();
        let continues = !raw.trim_start().starts_with('#')
            && trimmed.ends_with('\\')
            && !trimmed.ends_with("\\\\");
        if continues {
            let kept = trimmed[..trimmed.len() - 1].trim_end();
            if !pending.is_empty() {
                pending.push(' ');
            }
            pending.push_str(kept);
            continue;
        }
        if pending.is_empty() {
            lines.push(raw.to_owned());
        } else {
            pending.push(' ');
            pending.push_str(raw.trim());
            lines.push(std::mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        lines.push(pending);
    }
    lines
}

pub(super) fn tokenize_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (key, mut rest) = read_keyword(line)?;
    if key.is_empty() {
        return None;
    }
    let mut args = Vec::new();
    while let Some((arg, next)) = read_arg(rest) {
        if !arg.is_empty() {
            args.push(arg.to_owned());
        }
        rest = next;
    }
    Some((key.to_owned(), args))
}

fn read_keyword(input: &str) -> Option<(&str, &str)> {
    let end = input
        .find(|ch: char| ch.is_whitespace() || ch == '=')
        .unwrap_or(input.len());
    if end == 0 {
        return None;
    }
    let key = &input[..end];
    let mut rest = input[end..].trim_start();
    if let Some(stripped) = rest.strip_prefix('=') {
        rest = stripped.trim_start();
    }
    Some((key, rest))
}

fn read_arg(input: &str) -> Option<(&str, &str)> {
    let input = input.trim_start();
    if input.is_empty() || input.starts_with('#') {
        return None;
    }
    let mut chars = input.chars();
    let first = chars.next()?;
    if first == '"' || first == '\'' {
        let rest = &input[first.len_utf8()..];
        if let Some(end) = rest.find(first) {
            return Some((&rest[..end], &rest[end + first.len_utf8()..]));
        }
        return Some((rest, ""));
    }
    let end = input.find(char::is_whitespace).unwrap_or(input.len());
    Some((&input[..end], &input[end..]))
}
