//! Capability-sandboxed `$CONFIG/notes` filesystem storage and mutation actions.

use spark_plugin_guest::{ActionOutcome, HostApi};

use crate::{
    CLIPBOARD_FILE, CLIPBOARD_KV_KEY, META_FILE, NoteRecord, NotesMeta, PINNED_KV_KEY,
    SCRATCHPAD_FILE, extract_tags, format_timestamp, humanize_stem, join_path, parse_draft,
    parse_title_and_snippet, slug_stem, truncate_chars, validate_note_filename,
};

pub fn notes_dir(host: &impl HostApi) -> String {
    match host.get_context() {
        Ok(ctx) if !ctx.config_dir.trim().is_empty() => join_path(&ctx.config_dir, "notes"),
        _ => "$CONFIG/notes".to_owned(),
    }
}

pub fn load_notes(host: &impl HostApi, dir: &str) -> Vec<NoteRecord> {
    let meta = load_meta(host, dir);
    let Ok(entries) = host.fs_list_dir(dir) else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    for entry in entries.into_iter().filter(|e| !e.is_dir) {
        let Ok(filename) = validate_note_filename(&entry.name) else {
            continue;
        };
        let path = join_path(dir, &filename);
        let Ok(bytes) = host.fs_read_bytes(&path) else {
            continue;
        };
        let content = String::from_utf8_lossy(&bytes).into_owned();
        if content.trim().is_empty() {
            continue;
        }
        let mtime = host.fs_stat(&path).map(|s| s.modified_ms).unwrap_or(0);
        notes.push(build_record(&filename, path, content, mtime, &meta));
    }
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.modified_ms.cmp(&a.modified_ms))
            .then_with(|| a.filename.cmp(&b.filename))
    });
    notes
}

fn build_record(
    name: &str,
    path: String,
    content: String,
    modified_ms: u64,
    meta: &NotesMeta,
) -> NoteRecord {
    let (title, snippet) = parse_title_and_snippet(name, &content);
    let tags = extract_tags(&content);
    let pinned = meta.pinned.iter().any(|p| p.eq_ignore_ascii_case(name));
    NoteRecord {
        filename: name.to_owned(),
        path,
        title,
        snippet,
        content,
        tags,
        modified_ms,
        pinned,
    }
}

pub fn append_to_note(
    host: &impl HostApi,
    dir: &str,
    name: &str,
    text: &str,
) -> Result<NoteRecord, String> {
    let clean = validate_note_filename(name)?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("note text cannot be empty".into());
    }
    let now_ms = host.now_unix_ms();
    let (stamp, _) = format_timestamp(now_ms);
    let path = join_path(dir, &clean);
    let prev = host
        .fs_read_bytes(&path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let line = format!("- [{stamp}] {}", trimmed.replace('\n', " "));
    let next = if prev.trim().is_empty() {
        let h = if clean.eq_ignore_ascii_case(SCRATCHPAD_FILE) {
            "Scratchpad".into()
        } else {
            humanize_stem(&clean)
        };
        format!("# {h}\n\n{line}\n")
    } else if prev.ends_with('\n') {
        format!("{prev}{line}\n")
    } else {
        format!("{prev}\n{line}\n")
    };
    host.fs_write_bytes(&path, next.as_bytes(), false)?;
    Ok(build_record(
        &clean,
        path,
        next,
        now_ms,
        &load_meta(host, dir),
    ))
}

pub fn create_standalone_note(
    host: &impl HostApi,
    dir: &str,
    raw: &str,
) -> Result<NoteRecord, String> {
    let draft = parse_draft(raw);
    if draft.body.is_empty() {
        return Err("note text cannot be empty".into());
    }
    let now_ms = host.now_unix_ms();
    let (stamp, compact) = format_timestamp(now_ms);
    let title = draft
        .explicit_title
        .unwrap_or_else(|| truncate_chars(draft.body.lines().next().unwrap_or(&draft.body), 48));
    let name = next_free_filename(host, dir, &slug_stem(&title, &compact))?;
    let path = join_path(dir, &name);
    let body = format!("# {title}\n\n- [{stamp}] {}\n", draft.body);
    host.fs_write_bytes(&path, body.as_bytes(), false)?;
    Ok(build_record(
        &name,
        path,
        body,
        now_ms,
        &load_meta(host, dir),
    ))
}

fn next_free_filename(host: &impl HostApi, dir: &str, stem: &str) -> Result<String, String> {
    for idx in 1..=500u32 {
        let raw = if idx == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem}-{idx}.md")
        };
        let valid = validate_note_filename(&raw)?;
        if !host
            .fs_stat(&join_path(dir, &valid))
            .is_ok_and(|s| s.exists && s.size > 0)
        {
            return Ok(valid);
        }
    }
    Err("too many notes share the same title".into())
}

pub fn toggle_pin(host: &impl HostApi, dir: &str, filename: &str) -> Result<bool, String> {
    let valid = validate_note_filename(filename)?;
    let mut meta = load_meta(host, dir);
    let was_pinned = meta.pinned.iter().any(|p| p.eq_ignore_ascii_case(&valid));
    meta.pinned.retain(|p| !p.eq_ignore_ascii_case(&valid));
    if !was_pinned {
        meta.pinned.push(valid);
    }
    save_meta(host, dir, &meta)?;
    Ok(!was_pinned)
}

pub fn delete_note(host: &impl HostApi, dir: &str, filename: &str) -> Result<String, String> {
    let valid = validate_note_filename(filename)?;
    host.fs_write_bytes(&join_path(dir, &valid), b"", false)?;
    let mut meta = load_meta(host, dir);
    let len = meta.pinned.len();
    meta.pinned.retain(|p| !p.eq_ignore_ascii_case(&valid));
    if meta.pinned.len() != len {
        let _ = save_meta(host, dir, &meta);
    }
    Ok(valid)
}

pub fn read_clipboard_source(host: &impl HostApi, dir: &str) -> Option<String> {
    if let Some(v) = host.kv_get(CLIPBOARD_KV_KEY)
        && !v.trim().is_empty()
    {
        return Some(v.trim().to_owned());
    }
    let bytes = host.fs_read_bytes(&join_path(dir, CLIPBOARD_FILE)).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    (!text.trim().is_empty()).then(|| text.trim().to_owned())
}

pub fn execute_action(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    let dir = notes_dir(host);
    match action_id {
        "append-scratchpad" => {
            let s = append_to_note(host, &dir, SCRATCHPAD_FILE, payload)?;
            Ok(saved_outcome(
                format!("Appended note to {}", s.filename),
                Some("note ".into()),
            ))
        }
        "create-note" => {
            let s = create_standalone_note(host, &dir, payload)?;
            let stem = s.filename.strip_suffix(".md").unwrap_or(&s.filename);
            Ok(saved_outcome(
                format!("Created {}", s.filename),
                Some(format!("note {stem}")),
            ))
        }
        "toggle-pin" => {
            let valid = validate_note_filename(payload)?;
            let verb = if toggle_pin(host, &dir, &valid)? {
                "Pinned"
            } else {
                "Unpinned"
            };
            Ok(saved_outcome(format!("{verb} {valid}"), None))
        }
        "delete-note" => {
            let removed = delete_note(host, &dir, payload)?;
            Ok(saved_outcome(format!("Deleted {removed}"), None))
        }
        "append-clipboard" => execute_append_clipboard(host, &dir, payload),
        "copy-note" => {
            let valid = validate_note_filename(payload)?;
            let bytes = host.fs_read_bytes(&join_path(&dir, &valid))?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let _ = host.kv_set(CLIPBOARD_KV_KEY, &text);
            Ok(ActionOutcome {
                close_launcher: false,
                toast: Some(format!("Copied {valid}")),
                copy_text: Some(text),
                open_url: None,
                replace_query: None,
                refresh_results: false,
            })
        }
        other => Err(format!("unsupported quick-notes action `{other}`")),
    }
}

fn execute_append_clipboard(
    host: &impl HostApi,
    dir: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    let target = if payload.trim().is_empty() {
        SCRATCHPAD_FILE.into()
    } else {
        validate_note_filename(payload)?
    };
    let Some(clip) = read_clipboard_source(host, dir) else {
        return Ok(ActionOutcome {
            close_launcher: false,
            toast: Some("Paste clipboard after `note ` and press Enter".into()),
            copy_text: None,
            open_url: None,
            replace_query: Some("note ".into()),
            refresh_results: false,
        });
    };
    let saved = append_to_note(host, dir, &target, &clip)?;
    Ok(saved_outcome(
        format!("Appended clipboard to {}", saved.filename),
        None,
    ))
}

fn saved_outcome(toast: String, replace_query: Option<String>) -> ActionOutcome {
    ActionOutcome {
        close_launcher: false,
        toast: Some(toast),
        copy_text: None,
        open_url: None,
        replace_query,
        refresh_results: true,
    }
}

fn load_meta(host: &impl HostApi, dir: &str) -> NotesMeta {
    if let Ok(bytes) = host.fs_read_bytes(&join_path(dir, META_FILE))
        && let Ok(meta) = serde_json::from_slice::<NotesMeta>(&bytes)
    {
        return meta;
    }
    host.kv_get(PINNED_KV_KEY)
        .and_then(|raw| serde_json::from_str::<NotesMeta>(&raw).ok())
        .unwrap_or_default()
}

fn save_meta(host: &impl HostApi, dir: &str, meta: &NotesMeta) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(meta).map_err(|e| e.to_string())?;
    if let Ok(raw) = std::str::from_utf8(&json) {
        let _ = host.kv_set(PINNED_KV_KEY, raw);
    }
    host.fs_write_bytes(&join_path(dir, META_FILE), &json, false)
}
