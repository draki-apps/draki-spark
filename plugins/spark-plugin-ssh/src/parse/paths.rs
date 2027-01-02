use super::ConfigFs;

fn expand_home(raw: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if raw == "~" {
        return if home.is_empty() {
            raw.to_owned()
        } else {
            home.to_owned()
        };
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
        && !home.is_empty()
    {
        return join_path(home, rest);
    }
    raw.to_owned()
}

pub(super) fn expand_include_pattern(
    fs: &impl ConfigFs,
    raw: &str,
    ssh_dir: &str,
    home: &str,
) -> Vec<String> {
    let expanded = expand_home(raw.trim(), home);
    if expanded.is_empty() {
        return Vec::new();
    }
    let full = if is_absolute(&expanded) {
        expanded
    } else {
        join_path(ssh_dir, &expanded)
    };
    if !path_has_glob(&full) {
        return vec![full];
    }
    let (anchor, components) = split_glob(&full);
    let mut current = vec![anchor];
    for component in components {
        let mut next = Vec::new();
        if !has_glob(&component) {
            for dir in current {
                next.push(join_path(&dir, &component));
            }
        } else {
            for dir in current {
                let mut matched: Vec<String> = fs
                    .list(&dir)
                    .into_iter()
                    .filter(|name| component_matches(&component, name))
                    .map(|name| join_path(&dir, &name))
                    .collect();
                matched.sort();
                next.extend(matched);
            }
        }
        current = next;
        if current.is_empty() {
            break;
        }
    }
    current
}

pub(crate) fn component_matches(pattern: &str, name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if !pattern.starts_with('.') && name.starts_with('.') {
        return false;
    }
    glob_match(pattern, name)
}

pub(crate) fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern = pattern.as_bytes();
    let text = text.as_bytes();
    let mut pattern_index = 0;
    let mut text_index = 0;
    let mut star_pattern = None;
    let mut star_text = 0;
    while text_index < text.len() {
        if pattern_index < pattern.len()
            && (pattern[pattern_index] == b'?' || pattern[pattern_index] == text[text_index])
        {
            pattern_index += 1;
            text_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == b'*' {
            star_pattern = Some(pattern_index);
            star_text = text_index;
            pattern_index += 1;
        } else if let Some(saved) = star_pattern {
            star_text += 1;
            text_index = star_text;
            pattern_index = saved + 1;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == b'*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

fn path_has_glob(path: &str) -> bool {
    path_components(path).any(has_glob)
}

fn split_glob(path: &str) -> (String, Vec<String>) {
    let drive = windows_drive_prefix(path);
    let mut anchor = match drive {
        Some(prefix) => format!("{prefix}/"),
        None if path.starts_with('/') => "/".to_owned(),
        None => String::new(),
    };
    let mut rest = Vec::new();
    let mut globbing = false;
    let absolute = is_absolute(path);
    let body = match drive {
        Some(_) => &path[2..],
        None => path,
    };
    for component in path_components(body) {
        if component == "." {
            if globbing {
                rest.push(".".to_owned());
            }
        } else if component == ".." {
            if globbing {
                rest.push("..".to_owned());
            } else {
                anchor = pop_component(&anchor);
            }
        } else if !globbing && !has_glob(component) {
            anchor = push_component(&anchor, component, absolute || !anchor.is_empty());
        } else {
            globbing = true;
            rest.push(component.to_owned());
        }
    }
    if anchor.is_empty() {
        anchor.push('.');
    }
    (anchor, rest)
}

fn has_glob(text: &str) -> bool {
    text.contains('*') || text.contains('?')
}

/// Canonical path string with `.` and `..` collapsed. `None` if it leaves `ssh_dir`.
pub(super) fn canonical_inside(path: &str, ssh_dir: &str) -> Option<String> {
    let normalized = normalize_path(path)?;
    let root = normalize_path(ssh_dir)?;
    if path_is_within(&normalized, &root) {
        Some(normalized)
    } else {
        None
    }
}

fn normalize_path(path: &str) -> Option<String> {
    let drive = windows_drive_prefix(path);
    let absolute = is_absolute(path);
    let body = match drive {
        Some(_) => &path[2..],
        None => path,
    };
    let mut parts: Vec<&str> = Vec::new();
    for component in path_components(body) {
        if component.is_empty() || component == "." {
            continue;
        }
        if component == ".." {
            if parts.pop().is_none() && !absolute {
                return None;
            }
            continue;
        }
        parts.push(component);
    }
    if let Some(prefix) = drive {
        if parts.is_empty() {
            Some(format!("{prefix}/"))
        } else {
            Some(format!("{prefix}/{}", parts.join("/")))
        }
    } else if absolute {
        Some(format!("/{}", parts.join("/")))
    } else if parts.is_empty() {
        Some(".".to_owned())
    } else {
        Some(parts.join("/"))
    }
}

fn path_is_within(path: &str, root: &str) -> bool {
    if windows_drive_prefix(path).is_some() && windows_drive_prefix(root).is_some() {
        if !path[..2].eq_ignore_ascii_case(&root[..2]) {
            return false;
        }
        let path_tail = &path[2..];
        let root_tail = root[2..].trim_end_matches('/');
        return path_tail == root_tail
            || path_tail
                .strip_prefix(root_tail)
                .is_some_and(|rest| rest.starts_with('/'));
    }
    let root = root.trim_end_matches('/');
    if root.is_empty() {
        return path.starts_with('/');
    }
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn path_components(path: &str) -> impl Iterator<Item = &str> {
    path.split(['/', '\\']).filter(|part| !part.is_empty())
}

fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || windows_drive_prefix(path).is_some()
}

fn windows_drive_prefix(path: &str) -> Option<&str> {
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        Some(&path[..2])
    } else {
        None
    }
}

pub(super) fn parent_dir(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(0) => "/".to_owned(),
        Some(index) => {
            let head = &trimmed[..index];
            if head.len() == 2 && head.as_bytes()[1] == b':' {
                format!("{head}/")
            } else {
                head.to_owned()
            }
        }
        None => ".".to_owned(),
    }
}

fn join_path(dir: &str, child: &str) -> String {
    let child = child.trim_start_matches(['/', '\\']);
    if dir == "/" {
        format!("/{child}")
    } else if dir.ends_with('/') || dir.ends_with('\\') {
        format!("{dir}{child}")
    } else {
        format!("{dir}/{child}")
    }
}

fn push_component(anchor: &str, component: &str, rooted: bool) -> String {
    if !rooted {
        component.to_owned()
    } else {
        join_path(anchor, component)
    }
}

fn pop_component(anchor: &str) -> String {
    if let Some(prefix) = windows_drive_prefix(anchor) {
        let trimmed = anchor.trim_end_matches('/');
        if trimmed.len() <= 2 {
            return format!("{prefix}/");
        }
        return match trimmed.rfind('/') {
            Some(idx) if idx <= 2 => format!("{prefix}/"),
            Some(idx) => trimmed[..idx].to_owned(),
            None => format!("{prefix}/"),
        };
    }
    match anchor.rfind('/') {
        Some(0) => "/".to_owned(),
        Some(index) => anchor[..index].to_owned(),
        None => String::new(),
    }
}
