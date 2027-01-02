use std::cell::RefCell;

use spark_plugin_guest::{ActiveContext, ExecRequest, HostApi};

use super::editor::parse_location_payload;
use super::execute_with;
use super::tests::context;

struct SpawnHost {
    frontmost_app: Option<String>,
    kv_editor: Option<String>,
    available: Vec<&'static str>,
    spawned: RefCell<Vec<ExecRequest>>,
}

impl HostApi for SpawnHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        let mut ctx = context(Some("/work".into()), Some("/acct/dev".into()));
        ctx.frontmost_app = self.frontmost_app.clone();
        Ok(ctx)
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        (key == "preferred_editor")
            .then(|| self.kv_editor.clone())
            .flatten()
    }

    fn spawn_detached(&self, req: &ExecRequest) -> Result<(), String> {
        if self.available.iter().any(|bin| *bin == req.program) {
            self.spawned.borrow_mut().push(req.clone());
            Ok(())
        } else {
            Err(format!("command not found: {}", req.program))
        }
    }
}

#[test]
fn open_at_line_supports_code_goto_cursor_goto_and_zed_line_col() {
    // Default launches `code --goto path:line:col` when VS Code CLI is available.
    let vs_host = SpawnHost {
        frontmost_app: None,
        kv_editor: None,
        available: vec!["code", "cursor", "zed"],
        spawned: RefCell::new(Vec::new()),
    };
    let out = execute_with(&vs_host, "open-at-line", "/work/src/lib.rs:42:9").unwrap();
    assert!(out.close_launcher);
    let call = vs_host.spawned.borrow()[0].clone();
    assert_eq!(call.program, "code");
    assert_eq!(call.args, vec!["--goto", "/work/src/lib.rs:42:9"]);

    // Frontmost Cursor app prioritizes `cursor --goto path:line:col`!
    let cursor_host = SpawnHost {
        frontmost_app: Some("Cursor".into()),
        kv_editor: None,
        available: vec!["code", "cursor", "zed"],
        spawned: RefCell::new(Vec::new()),
    };
    execute_with(&cursor_host, "open-at-line", "/work/src/lib.rs:17:3").unwrap();
    let call = &cursor_host.spawned.borrow()[0];
    assert_eq!(call.program, "cursor");
    assert_eq!(call.args, vec!["--goto", "/work/src/lib.rs:17:3"]);

    // Fallback when `code` and `cursor` are missing launches `zed path:line:col`!
    let zed_only = SpawnHost {
        frontmost_app: None,
        kv_editor: None,
        available: vec!["zed"],
        spawned: RefCell::new(Vec::new()),
    };
    let zed_out = execute_with(
        &zed_only,
        "open-at-line",
        r"C:\Accounts\dev\work\src\main.rs:88:12",
    )
    .unwrap();
    assert!(zed_out.toast.as_deref().unwrap_or("").contains("Zed"));
    let call = &zed_only.spawned.borrow()[0];
    assert_eq!(call.program, "zed");
    assert_eq!(call.args, vec![r"C:\Accounts\dev\work\src\main.rs:88:12"]);

    // Explicit editor action IDs (`open-code`, `open-cursor`, `open-zed`) work directly too.
    execute_with(&vs_host, "open-zed", "/tmp/a:b/mod.rs:5:1").unwrap();
    let last = vs_host.spawned.borrow().last().cloned().unwrap();
    assert_eq!(last.program, "zed");
    assert_eq!(last.args, vec!["/tmp/a:b/mod.rs:5:1"]);
}

#[test]
fn location_payload_blocks_relative_and_option_injection_paths() {
    assert_eq!(
        parse_location_payload("/tmp/a:b/file.rs:10:4").unwrap(),
        ("/tmp/a:b/file.rs".into(), 10, 4)
    );
    assert!(parse_location_payload("--inspect=0.0.0.0:10:1").is_err());
    assert!(parse_location_payload("relative/path.rs:10:1").is_err());
    assert!(parse_location_payload("/tmp/file.rs:0:1").is_err());
    assert!(parse_location_payload("/tmp/file.rs\n:1:1").is_err());
}
