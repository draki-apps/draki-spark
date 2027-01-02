use std::cell::RefCell;
use std::collections::BTreeMap;

use spark_plugin_guest::{
    ActionKind, ActiveContext, FsDirEntry, FsStat, HostApi, QueryInput, SparkGuestPlugin,
};

use super::guest::{execute_with, query_with};
use crate::{CLIPBOARD_KV_KEY, QuickNotesPlugin, extract_tags, validate_note_filename};

#[derive(Clone)]
struct StoredFile {
    bytes: Vec<u8>,
    modified_ms: u64,
}

struct MockHost {
    os: String,
    config_dir: String,
    now_ms: RefCell<u64>,
    files: RefCell<BTreeMap<String, StoredFile>>,
    kv: RefCell<BTreeMap<String, String>>,
    canceled: bool,
}

impl MockHost {
    fn new(os: &str, config_dir: &str, now_ms: u64) -> Self {
        Self {
            os: os.into(),
            config_dir: config_dir.into(),
            now_ms: RefCell::new(now_ms),
            files: RefCell::new(BTreeMap::new()),
            kv: RefCell::new(BTreeMap::new()),
            canceled: false,
        }
    }

    fn seed_file(&self, path: &str, content: &str, modified_ms: u64) {
        self.files.borrow_mut().insert(
            path.into(),
            StoredFile {
                bytes: content.as_bytes().to_vec(),
                modified_ms,
            },
        );
    }

    fn advance_ms(&self, delta: u64) {
        let mut current = self.now_ms.borrow_mut();
        *current += delta;
    }
}

impl HostApi for MockHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn now_unix_ms(&self) -> u64 {
        *self.now_ms.borrow()
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.borrow().get(key).cloned()
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        self.kv.borrow_mut().insert(key.into(), value.into());
        Ok(())
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: self.config_dir.clone(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        if let Some(file) = self.files.borrow().get(path) {
            return Ok(FsStat {
                exists: true,
                is_dir: false,
                is_file: true,
                size: u64::try_from(file.bytes.len()).unwrap_or(0),
                modified_ms: file.modified_ms,
            });
        }
        Ok(FsStat {
            exists: false,
            is_dir: false,
            is_file: false,
            size: 0,
            modified_ms: 0,
        })
    }

    fn fs_list_dir(&self, dir: &str) -> Result<Vec<FsDirEntry>, String> {
        let sep = if dir.contains('\\') && !dir.contains('/') {
            '\\'
        } else {
            '/'
        };
        let prefix = format!("{}{sep}", dir.trim_end_matches(['/', '\\']));
        let mut out = Vec::new();
        for (path, file) in self.files.borrow().iter() {
            if let Some(name) = path.strip_prefix(&prefix)
                && !name.contains(['/', '\\'])
            {
                out.push(FsDirEntry {
                    name: name.into(),
                    path: path.clone(),
                    is_dir: false,
                    size: u64::try_from(file.bytes.len()).unwrap_or(0),
                });
            }
        }
        Ok(out)
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .borrow()
            .get(path)
            .map(|f| f.bytes.clone())
            .ok_or_else(|| format!("missing {path}"))
    }

    fn fs_write_bytes(&self, path: &str, data: &[u8], _owner_only: bool) -> Result<(), String> {
        let modified_ms = *self.now_ms.borrow();
        self.files.borrow_mut().insert(
            path.into(),
            StoredFile {
                bytes: data.to_vec(),
                modified_ms,
            },
        );
        Ok(())
    }
}

fn query_input(trigger: &str, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: if terms.is_empty() {
            trigger.into()
        } else {
            format!("{trigger} {terms}")
        },
        trigger: Some(trigger.into()),
        terms: terms.into(),
        limit: 20,
    }
}

#[test]
fn manifest_and_guest_info_stay_aligned_and_sandboxed() {
    let info = QuickNotesPlugin::info();
    let manifest = include_str!("../spark-plugin.toml");
    assert_eq!(info.id, "quick-notes");
    assert_eq!(info.default_trigger, "note");
    assert!(manifest.contains("trigger = \"note\""));
    assert!(manifest.contains("aliases = [\"notes\", \"memo\"]"));
    assert!(manifest.contains("allowed_paths = [\"$CONFIG/notes\"]"));
    assert!(manifest.contains("\"fs:read\""));
    assert!(manifest.contains("\"fs:write\""));
    assert!(manifest.contains("\"clipboard\""));
    assert!(!manifest.contains("\"exec\""));
    assert!(!manifest.contains("\"http\""));
}

#[test]
fn triggers_aliases_and_scratchpad_append_workflow() {
    let host = MockHost::new("macos", "/cfg/spark", 1_767_312_000_000);
    assert!(
        query_with(&host, &query_input("gh", "test"))
            .unwrap()
            .is_empty()
    );

    let draft_rows = query_with(&host, &query_input("note", "Ship v0.4 release #todo")).unwrap();
    assert_eq!(draft_rows[0].id, "quick-notes:append-scratchpad");
    assert_eq!(draft_rows[0].badge.as_deref(), Some("#todo"));
    assert_eq!(draft_rows[1].id, "quick-notes:create-note");

    let outcome = execute_with(&host, "append-scratchpad", "Ship v0.4 release #todo").unwrap();
    assert!(outcome.refresh_results);
    assert_eq!(outcome.replace_query.as_deref(), Some("note "));
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Appended note to scratchpad.md")
    );

    host.advance_ms(60_000);
    execute_with(&host, "append-scratchpad", "Verify Windows build #ci").unwrap();

    for alias in ["note", "notes", "memo"] {
        let listed = query_with(&host, &query_input(alias, "")).unwrap();
        assert_eq!(listed[0].id, "quick-notes:note:scratchpad.md");
        assert_eq!(listed[0].title, "Scratchpad");
        assert!(listed[0].subtitle.contains("Verify Windows build #ci"));
        assert_eq!(listed[0].primary_action.label, "Copy Note");
        assert_eq!(listed[0].primary_action.kind, ActionKind::CopyText);
        let labels: Vec<&str> = listed[0]
            .secondary_actions
            .iter()
            .map(|a| a.label.as_str())
            .collect();
        assert_eq!(
            labels,
            vec![
                "Open in Editor",
                "Pin Note",
                "Append Clipboard as Note",
                "Delete Note",
            ]
        );
    }
}

#[test]
fn standalone_creation_recency_sorting_pin_and_delete() {
    let host = MockHost::new("linux", "/cfg/spark", 1_767_312_000_000);
    execute_with(
        &host,
        "create-note",
        "Architecture :: Keep plugins data-only #design",
    )
    .unwrap();
    host.advance_ms(5_000);
    execute_with(&host, "create-note", "Architecture :: Follow-up item").unwrap();

    let rows = query_with(&host, &query_input("note", "")).unwrap();
    assert_eq!(rows[0].id, "quick-notes:note:architecture-2.md");
    assert_eq!(rows[1].id, "quick-notes:note:architecture.md");

    // Pin older note -> moves above newer unpinned note.
    let pin_out = execute_with(&host, "toggle-pin", "architecture.md").unwrap();
    assert_eq!(pin_out.toast.as_deref(), Some("Pinned architecture.md"));
    let after_pin = query_with(&host, &query_input("note", "")).unwrap();
    assert_eq!(after_pin[0].id, "quick-notes:note:architecture.md");
    assert_eq!(after_pin[0].badge.as_deref(), Some("Pinned · #design"));
    assert_eq!(after_pin[0].secondary_actions[1].label, "Unpin Note");

    // Unpin restores recency order.
    let unpin_out = execute_with(&host, "toggle-pin", "architecture.md").unwrap();
    assert_eq!(unpin_out.toast.as_deref(), Some("Unpinned architecture.md"));
    let after_unpin = query_with(&host, &query_input("note", "")).unwrap();
    assert_eq!(after_unpin[0].id, "quick-notes:note:architecture-2.md");

    // Delete wipes bytes and hides deleted note from queries.
    let del_out = execute_with(&host, "delete-note", "architecture-2.md").unwrap();
    assert_eq!(del_out.toast.as_deref(), Some("Deleted architecture-2.md"));
    let after_del = query_with(&host, &query_input("note", "")).unwrap();
    assert_eq!(after_del[0].id, "quick-notes:note:architecture.md");
    assert_eq!(
        host.fs_read_bytes("/cfg/spark/notes/architecture-2.md")
            .unwrap(),
        b""
    );
}

#[test]
fn tag_extraction_and_filtering_ignore_headings_paths_and_hex_colors() {
    let md =
        "# Heading\nCheck docs/#section and #F59E0B color.\n- Ship #Todo and #work/q1 plus #待办!";
    assert_eq!(extract_tags(md), vec!["todo", "work/q1", "待办"]);

    let host = MockHost::new("macos", "/cfg/spark", 1_767_312_000_000);
    host.seed_file(
        "/cfg/spark/notes/roadmap.md",
        "# Roadmap\n\n- Finish quick notes #todo #pm\n",
        100,
    );
    host.seed_file(
        "/cfg/spark/notes/journal.md",
        "# Journal\n\n- Quiet reflection #personal\n",
        200,
    );

    let todo_rows = query_with(&host, &query_input("note", "#todo")).unwrap();
    assert_eq!(todo_rows[0].id, "quick-notes:note:roadmap.md");
    assert!(
        !todo_rows
            .iter()
            .any(|r| r.id == "quick-notes:note:journal.md")
    );

    let tag_dir = query_with(&host, &query_input("memo", "#")).unwrap();
    assert!(tag_dir.iter().any(|r| r.title == "#todo"
        && r.primary_action.kind == ActionKind::CompleteQuery
        && r.primary_action.target == "memo #todo"));
}

#[test]
fn clipboard_append_and_windows_paths_and_filename_sanitization() {
    let host = MockHost::new("windows", r"C:\cfg\spark", 1_767_312_000_000);
    let empty_clip = execute_with(&host, "append-clipboard", "scratchpad.md").unwrap();
    assert_eq!(empty_clip.replace_query.as_deref(), Some("note "));

    host.kv_set(CLIPBOARD_KV_KEY, "Copied stack trace #bug")
        .unwrap();
    let saved_clip = execute_with(&host, "append-clipboard", "").unwrap();
    assert!(saved_clip.refresh_results);
    assert_eq!(
        saved_clip.toast.as_deref(),
        Some("Appended clipboard to scratchpad.md")
    );
    let rows = query_with(&host, &query_input("note", "stack trace")).unwrap();
    assert_eq!(rows[0].id, "quick-notes:note:scratchpad.md");
    assert_eq!(
        rows[0].path.as_deref(),
        Some(r"C:\cfg\spark\notes\scratchpad.md")
    );

    for unsafe_name in [
        "",
        "..",
        "../secret.md",
        r"..\secret.md",
        "sub/note.md",
        r"sub\note.md",
        "bad\0name.md",
        ".notes-meta.json",
        ".hidden.md",
        "CON.md",
        "lpt1.md",
        "plain.txt",
    ] {
        assert!(
            validate_note_filename(unsafe_name).is_err(),
            "expected `{unsafe_name}` to be rejected"
        );
        assert!(execute_with(&host, "delete-note", unsafe_name).is_err());
    }
}
