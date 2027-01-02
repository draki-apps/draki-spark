//! WASM guest adapter, query ranking, `#tag` filtering, and launcher result rows.

use std::cmp::Reverse;

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, QueryInput, ResultItem, Scorer, item_action,
};

use super::store::{execute_action, load_notes, notes_dir};
use crate::{
    NoteRecord, SCRATCHPAD_FILE, collect_tag_counts, extract_tags, format_tag_list,
    format_timestamp, is_note_trigger, join_path, note_badge, parse_draft, slug_stem,
    truncate_chars,
};

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().unwrap_or("");
    if !trigger.is_empty() && !is_note_trigger(trigger) {
        return Ok(Vec::new());
    }
    let trig = if trigger.trim().is_empty() {
        "note"
    } else {
        trigger.trim()
    };
    let dir = notes_dir(host);
    let notes = load_notes(host, &dir);
    let terms = input.terms.trim();

    let mut items = if terms.is_empty() {
        empty_query_rows(&notes)
    } else if let Some(tag_expr) = terms.strip_prefix('#') {
        tag_query_rows(host, &dir, &notes, trig, tag_expr)
    } else {
        search_and_capture_rows(host, &dir, &notes, terms)
    };
    let limit = usize::try_from(input.limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    Ok(items)
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    execute_action(host, action_id, payload)
}

fn empty_query_rows(notes: &[NoteRecord]) -> Vec<ResultItem> {
    let mut rows: Vec<ResultItem> = notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let rank = 5_000_i64.saturating_sub(i64::try_from(i).unwrap_or(0));
            note_row(n, rank + if n.pinned { 1_000 } else { 0 })
        })
        .collect();
    let clip_score = if rows.is_empty() { 6_000 } else { 200 };
    rows.push(clipboard_capture_row(clip_score));
    rows
}

fn tag_query_rows(
    host: &impl HostApi,
    dir: &str,
    notes: &[NoteRecord],
    trigger: &str,
    tag_expr: &str,
) -> Vec<ResultItem> {
    let trimmed = tag_expr.trim();
    if trimmed.is_empty() {
        let mut rows = tag_directory_rows(notes, trigger);
        for (i, n) in notes.iter().filter(|n| !n.tags.is_empty()).enumerate() {
            rows.push(note_row(
                n,
                2_000_i64.saturating_sub(i64::try_from(i).unwrap_or(0)),
            ));
        }
        return rows;
    }
    let (raw_tag, extra) = match trimmed.split_once(char::is_whitespace) {
        Some((t, r)) => (t.to_lowercase(), r.trim()),
        None => (trimmed.to_lowercase(), ""),
    };
    let (mut scorer, mut rows) = (Scorer::new(extra), Vec::new());
    for (idx, note) in notes.iter().enumerate() {
        let exact = note.tags.iter().any(|t| t == &raw_tag);
        let prefix = note.tags.iter().any(|t| t.starts_with(&raw_tag));
        if !exact && !prefix {
            continue;
        }
        let tag_hay = format_tag_list(&note.tags);
        let Some(t_score) = (if extra.is_empty() {
            Some(100)
        } else {
            scorer.score(&[&note.title, &note.filename, &note.content, &tag_hay])
        }) else {
            continue;
        };
        let boost = if note.pinned { 600 } else { 0 } + if exact { 400 } else { 150 };
        let rec = 200_i64.saturating_sub(i64::try_from(idx).unwrap_or(0));
        rows.push(note_row(note, 3_000 + boost + t_score + rec));
    }
    let base = if rows.is_empty() { 9_000 } else { 900 };
    rows.extend(capture_rows(host, dir, &format!("#{trimmed}"), base));
    rows.sort_by_key(|row| Reverse(row.score));
    rows
}

fn tag_directory_rows(notes: &[NoteRecord], trigger: &str) -> Vec<ResultItem> {
    collect_tag_counts(notes)
        .into_iter()
        .enumerate()
        .map(|(idx, (tag, count))| {
            let query = format!("{trigger} #{tag}");
            let noun = if count == 1 { "note" } else { "notes" };
            let act = item_action(
                "filter-tag",
                "Filter Tag",
                "↩",
                ActionKind::CompleteQuery,
                &query,
            );
            let sub = format!("Filter {count} {noun} tagged #{tag}");
            let score = 4_000_i64.saturating_sub(i64::try_from(idx).unwrap_or(0));
            let mut row = base_row(
                format!("quick-notes:tag:{tag}"),
                format!("#{tag}"),
                sub,
                score,
                act,
            );
            row.badge = Some(count.to_string());
            row.autocomplete = Some(query);
            row
        })
        .collect()
}

fn search_and_capture_rows(
    host: &impl HostApi,
    dir: &str,
    notes: &[NoteRecord],
    terms: &str,
) -> Vec<ResultItem> {
    let (draft, mut scorer, mut matched) = (parse_draft(terms), Scorer::new(terms), Vec::new());
    for (idx, note) in notes.iter().enumerate() {
        let tag_hay = format_tag_list(&note.tags);
        let fields = [
            &note.title,
            &note.filename,
            &note.snippet,
            &note.content,
            &tag_hay,
        ];
        let Some(score) = scorer.score(&fields.map(String::as_str)) else {
            continue;
        };
        let pin = if note.pinned { 500 } else { 0 };
        let rec = 150_i64.saturating_sub(i64::try_from(idx).unwrap_or(0));
        matched.push(note_row(note, 2_500 + score + pin + rec));
    }
    if !draft.body.is_empty() {
        let base = if draft.force_capture || matched.is_empty() {
            9_500
        } else {
            1_600
        };
        matched.extend(capture_rows(host, dir, terms, base));
    }
    matched.sort_by_key(|row| Reverse(row.score));
    matched
}

fn capture_rows(host: &impl HostApi, dir: &str, raw: &str, base: i64) -> Vec<ResultItem> {
    let draft = parse_draft(raw);
    let (stamp, compact) = format_timestamp(host.now_unix_ms());
    let tags = extract_tags(&draft.body);
    let tag_badge = (!tags.is_empty()).then(|| format_tag_list(&tags));
    let scratch_path = join_path(dir, SCRATCHPAD_FILE);
    let line = format!("- [{stamp}] {}", draft.body.replace('\n', " "));

    let mut sec = vec![
        exec_act("create-note", "Create New Note File", "⌘N", raw, "filename"),
        copy_act("copy-entry", "⌘C", &line),
    ];
    if host.fs_stat(&scratch_path).is_ok_and(|s| s.exists) {
        sec.push(open_act(&scratch_path));
    }
    let append_act = exec_act(
        "append-scratchpad",
        "Append to Scratchpad",
        "↩",
        &draft.body,
        "file",
    );
    let scratch_title = format!("Save to Scratchpad: {}", truncate_chars(&draft.body, 56));
    let scratch_sub = format!("{SCRATCHPAD_FILE} · Append timestamped Markdown [{stamp}]");
    let mut scratch = base_row(
        "quick-notes:append-scratchpad",
        scratch_title,
        scratch_sub,
        base,
        append_act,
    );
    scratch.badge = tag_badge.clone().or_else(|| Some("Scratchpad".into()));
    scratch.preview_text = Some(format!("# Scratchpad\n\n{line}\n"));
    scratch.secondary_actions = sec;

    let title = draft
        .explicit_title
        .unwrap_or_else(|| truncate_chars(draft.body.lines().next().unwrap_or(&draft.body), 48));
    let slug = slug_stem(&title, &compact);
    let md = format!("# {title}\n\n- [{stamp}] {}\n", draft.body);
    let create_act = exec_act("create-note", "Create New Note", "↩", raw, "filename");
    let create_sub = format!("{slug}.md · Save standalone Markdown file");
    let mut create = base_row(
        "quick-notes:create-note",
        format!("Create New Note: {title}"),
        create_sub,
        base - 50,
        create_act,
    );
    create.badge = tag_badge.or_else(|| Some("New .md".into()));
    create.preview_text = Some(md.clone());
    create.secondary_actions = vec![copy_act("copy-markdown", "⌘C", &md)];
    vec![scratch, create]
}

fn clipboard_capture_row(score: i64) -> ResultItem {
    let lbl = "Append Clipboard as Note";
    let act = exec_act(
        "append-clipboard",
        lbl,
        "↩",
        SCRATCHPAD_FILE,
        "copy-absolute",
    );
    let sub = format!("Append clipboard text as a timestamped note in {SCRATCHPAD_FILE}");
    let mut row = base_row("quick-notes:append-clipboard", lbl, sub, score, act);
    row.icon_key = "clipboard".into();
    row.badge = Some("Clipboard".into());
    row
}

fn note_row(note: &NoteRecord, score: i64) -> ResultItem {
    let pin_lbl = if note.pinned {
        "Unpin Note"
    } else {
        "Pin Note"
    };
    let sub = format!("{} · {}", note.filename, note.snippet);
    let id = format!("quick-notes:note:{}", note.filename);
    let mut row = base_row(
        id,
        note.title.clone(),
        sub,
        score,
        copy_act("copy-note", "↩", &note.content),
    );
    row.badge = Some(note_badge(note));
    row.path = Some(note.path.clone());
    row.preview_text = Some(truncate_chars(&note.content, 600));
    row.autocomplete = Some(format!("note {}", note.title));
    let clip_lbl = "Append Clipboard as Note";
    row.secondary_actions = vec![
        open_act(&note.path),
        exec_act("toggle-pin", pin_lbl, "⌘P", &note.filename, "filename"),
        exec_act(
            "append-clipboard",
            clip_lbl,
            "⌘⇧V",
            &note.filename,
            "copy-absolute",
        ),
        exec_act("delete-note", "Delete Note", "⌘⌫", &note.filename, "trash"),
    ];
    row
}

fn base_row(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    score: i64,
    primary_action: ItemAction,
) -> ResultItem {
    ResultItem {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "file".into(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score,
        primary_action,
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn exec_act(id: &str, label: &str, hint: &str, target: &str, icon: &str) -> ItemAction {
    let mut act = item_action(id, label, hint, ActionKind::PluginExecute, target);
    act.icon_key = Some(icon.into());
    act
}

fn copy_act(id: &str, hint: &str, text: &str) -> ItemAction {
    let mut act = item_action(id, "Copy Note", hint, ActionKind::CopyText, text);
    act.icon_key = Some("copy".into());
    act
}

fn open_act(path: &str) -> ItemAction {
    let mut act = item_action(
        "open-editor",
        "Open in Editor",
        "⌘O",
        ActionKind::OpenPath,
        path,
    );
    act.icon_key = Some("code".into());
    act
}
