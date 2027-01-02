//! Direct non-shell editor launch at exact `path:line:col` for VS Code, Cursor, and Zed.

use std::path::Path;

use spark_plugin_guest::{ActionOutcome, ActiveContext, ExecRequest, HostApi};

use super::parse::is_windows_drive_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorCli {
    Code,
    Cursor,
    Zed,
}

impl EditorCli {
    pub const fn program(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Cursor => "cursor",
            Self::Zed => "zed",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Code => "VS Code",
            Self::Cursor => "Cursor",
            Self::Zed => "Zed",
        }
    }

    pub fn from_hint(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return None;
        }
        if lower.contains("cursor") {
            Some(Self::Cursor)
        } else if lower.contains("zed") {
            Some(Self::Zed)
        } else if lower.contains("code") || lower.contains("vscode") {
            Some(Self::Code)
        } else {
            None
        }
    }

    pub fn build_exec_request(self, path: &str, line: u32, col: u32) -> ExecRequest {
        let location = format!("{path}:{}:{}", line.max(1), col.max(1));
        let args = match self {
            Self::Code | Self::Cursor => vec!["--goto".to_owned(), location],
            Self::Zed => vec![location],
        };
        ExecRequest {
            program: self.program().to_owned(),
            args,
            cwd: None,
            env: Vec::new(),
            stdin: None,
            timeout_ms: None,
        }
    }
}

/// Parses `<abs_path>:<line>:<col>` from the right so Windows drive paths (`C:\...`)
/// and directories containing `:` remain intact, while blocking flag/control injection.
pub fn parse_location_payload(payload: &str) -> Result<(String, u32, u32), String> {
    let trimmed = payload.trim();
    let (before_col, col_raw) = trimmed
        .rsplit_once(':')
        .ok_or_else(|| "invalid location payload: missing `:line:col`".to_owned())?;
    let (raw_path, line_raw) = before_col
        .rsplit_once(':')
        .ok_or_else(|| "invalid location payload: missing `:line`".to_owned())?;
    let line = line_raw
        .parse::<u32>()
        .map_err(|_| "invalid line number".to_owned())?;
    let col = col_raw
        .parse::<u32>()
        .map_err(|_| "invalid column number".to_owned())?;
    if line == 0 {
        return Err("line number must be >= 1".to_owned());
    }
    validate_target_path(raw_path)?;
    Ok((raw_path.to_owned(), line, col.max(1)))
}

fn validate_target_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("file path is empty".to_owned());
    }
    if path.starts_with('-') {
        return Err("refusing option-like file path".to_owned());
    }
    if path.chars().any(char::is_control) {
        return Err("refusing file path with control characters".to_owned());
    }
    let is_abs = Path::new(path).is_absolute() || is_windows_drive_path(path);
    if !is_abs {
        return Err("editor jump requires an absolute path".to_owned());
    }
    Ok(())
}

pub fn candidate_editors(
    action_id: &str,
    context: Option<&ActiveContext>,
    kv_editor: Option<&str>,
) -> Result<Vec<EditorCli>, String> {
    match action_id {
        "open-code" | "open-vscode" => return Ok(vec![EditorCli::Code]),
        "open-cursor" => return Ok(vec![EditorCli::Cursor]),
        "open-zed" => return Ok(vec![EditorCli::Zed]),
        "open-at-line" => {}
        other => return Err(format!("unsupported live grep action `{other}`")),
    }

    let preferred = kv_editor
        .and_then(EditorCli::from_hint)
        .or_else(|| {
            context
                .and_then(|ctx| ctx.frontmost_app.as_deref())
                .and_then(EditorCli::from_hint)
        })
        .or_else(|| {
            context
                .and_then(|ctx| ctx.frontmost_bundle_id.as_deref())
                .and_then(EditorCli::from_hint)
        });

    let mut order = Vec::with_capacity(3);
    if let Some(first) = preferred {
        order.push(first);
    }
    for fallback in [EditorCli::Code, EditorCli::Cursor, EditorCli::Zed] {
        if !order.contains(&fallback) {
            order.push(fallback);
        }
    }
    Ok(order)
}

pub fn execute_open_at_line(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    let (path, line, col) = parse_location_payload(payload)?;
    let context = host.get_context().ok();
    let kv_pref = host.kv_get("preferred_editor");
    let editors = candidate_editors(action_id, context.as_ref(), kv_pref.as_deref())?;

    let mut last_err = String::new();
    for editor in editors {
        let req = editor.build_exec_request(&path, line, col);
        match host.spawn_detached(&req) {
            Ok(()) => {
                let file_name = path
                    .rsplit(['/', '\\'])
                    .find(|seg| !seg.is_empty())
                    .unwrap_or(&path);
                return Ok(ActionOutcome {
                    close_launcher: true,
                    toast: Some(format!(
                        "Opened {file_name}:{line}:{col} in {}",
                        editor.label()
                    )),
                    copy_text: None,
                    open_url: None,
                    replace_query: None,
                    refresh_results: false,
                });
            }
            Err(err) => {
                last_err = err;
            }
        }
    }
    Err(if last_err.is_empty() {
        "could not launch editor CLI (code, cursor, or zed)".to_owned()
    } else {
        format!("could not launch editor CLI: {last_err}")
    })
}
