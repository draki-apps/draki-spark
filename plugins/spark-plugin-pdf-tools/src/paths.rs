//! Cross-OS PDF path helpers and safe error redaction.

pub(super) fn validate_output_path(path: &str) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.split(['/', '\\']).any(|segment| segment == "..")
    {
        return Err("refusing unsafe output path".into());
    }
    Ok(())
}

pub(super) fn is_pdf_path(path: &str) -> bool {
    let name = file_name(path);
    ends_with_pdf(name)
}

fn ends_with_pdf(name: &str) -> bool {
    name.len() > 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".pdf")
}

pub(super) fn parent_dir(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(0) => &trimmed[..1],
        Some(idx) => {
            let head = &trimmed[..idx];
            if head.len() == 2 && head.as_bytes()[1] == b':' {
                &trimmed[..idx + 1]
            } else {
                head
            }
        }
        None => ".",
    }
}

pub(super) fn file_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
}

pub(super) fn pdf_stem(path: &str) -> String {
    let name = file_name(path);
    let stem = if ends_with_pdf(name) {
        &name[..name.len() - 4]
    } else {
        name
    };
    let clean = stem.trim().trim_matches('.');
    if clean.is_empty() || clean.starts_with('-') {
        "document".to_owned()
    } else {
        clean.to_owned()
    }
}

pub(super) fn non_clobber_cross_os(
    dir: &str,
    stem: &str,
    ext: Option<&str>,
    occupied: impl Fn(&str) -> bool,
) -> String {
    let sep = if dir.contains('\\') && !dir.contains('/') {
        '\\'
    } else {
        '/'
    };
    let prefix = dir.trim_end_matches(['/', '\\']);
    let mut index = 1u32;
    loop {
        let base = if index <= 1 {
            stem.to_owned()
        } else {
            format!("{stem} ({index})")
        };
        let leaf = match ext {
            Some(ext) => format!("{base}.{ext}"),
            None => base,
        };
        let candidate = if prefix.is_empty() {
            format!("{sep}{leaf}")
        } else {
            format!("{prefix}{sep}{leaf}")
        };
        if !occupied(&candidate) || index >= 10_000 {
            return candidate;
        }
        index += 1;
    }
}

pub(super) fn redact_path(message: &str, path: &str) -> String {
    if path.is_empty() {
        return message.to_owned();
    }
    message.replace(path, file_name(path))
}

pub(super) fn redact_all_paths(message: &str, inputs: &[String], output: &str) -> String {
    let mut clean = redact_path(message, output);
    for input in inputs {
        clean = redact_path(&clean, input);
    }
    clean
}
