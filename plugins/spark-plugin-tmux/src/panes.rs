//! `tmux` trigger: list panes, browse their directories, or switch the tmux client to them.

use spark_plugin_guest::{
    ActionOutcome, HostApi, QueryInput, ResultItem, Scorer, action_complete, action_copy,
    action_exec, action_open_path, action_reveal, outcome_toast,
};

use crate::exec::{QUERY_TIMEOUT_MS, run_ok};

pub(crate) const PANE_FORMAT: &str = "#{session_name}\t#{window_index}\t#{window_name}\t#{pane_index}\t#{pane_current_path}\t#{pane_current_command}\t#{pane_active}\t#{window_active}\t#{session_attached}";
const SWITCH_ACTION: &str = "switch";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pane {
    pub session: String,
    pub window_index: u32,
    pub window_name: String,
    pub pane_index: u32,
    pub path: String,
    pub command: String,
    pub pane_active: bool,
    pub window_active: bool,
    pub attached: bool,
}

impl Pane {
    pub fn target(&self) -> String {
        format!("{}:{}.{}", self.session, self.window_index, self.pane_index)
    }

    /// The pane an attached client is looking at right now.
    pub fn is_current(&self) -> bool {
        self.attached && self.window_active && self.pane_active
    }
}

pub(crate) fn parse_panes(text: &str) -> Vec<Pane> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.trim_end_matches(['\r', '\n']).split('\t').collect();
            if fields.len() < 9 {
                return None;
            }
            let flag = |value: &str| value.trim() != "0" && !value.trim().is_empty();
            Some(Pane {
                session: fields[0].to_owned(),
                window_index: fields[1].trim().parse().ok()?,
                window_name: fields[2].to_owned(),
                pane_index: fields[3].trim().parse().ok()?,
                path: fields[4].to_owned(),
                command: fields[5].to_owned(),
                pane_active: flag(fields[6]),
                window_active: flag(fields[7]),
                attached: flag(fields[8]),
            })
        })
        .collect()
}

pub(crate) fn query_with(
    host: &impl HostApi,
    input: &QueryInput,
) -> Result<Vec<ResultItem>, String> {
    let args = ["list-panes", "-a", "-F", PANE_FORMAT];
    let panes = match run_ok(host, "tmux", &args, QUERY_TIMEOUT_MS) {
        Ok(text) => parse_panes(&text),
        Err(err) if is_no_server(&err) => return Ok(vec![no_server_item()]),
        Err(err) => return Err(err),
    };
    let mut scorer = Scorer::new(&input.terms);
    let mut items: Vec<ResultItem> = panes
        .iter()
        .filter_map(|pane| {
            let target = pane.target();
            let fields = [
                target.as_str(),
                pane.window_name.as_str(),
                pane.command.as_str(),
                pane.path.as_str(),
            ];
            let score = scorer.score(&fields)? + if pane.is_current() { 20 } else { 0 };
            Some(pane_item(pane, score))
        })
        .collect();
    items.sort_by(|left, right| right.score.cmp(&left.score).then(left.id.cmp(&right.id)));
    items.truncate(input.limit.max(1) as usize);
    Ok(items)
}

fn pane_item(pane: &Pane, score: i64) -> ResultItem {
    let target = pane.target();
    let browse = browse_query(&pane.path);
    let mut primary = action_complete("browse", browse.clone());
    primary.label = "Browse Directory".to_owned();
    primary.shortcut_hint = "↩".to_owned();
    let mut copy = action_copy("copy-path", pane.path.clone());
    copy.label = "Copy Path".to_owned();
    copy.shortcut_hint = "⌘C".to_owned();
    let mut switch = action_exec(SWITCH_ACTION, "Switch tmux Client Here", target.clone());
    switch.shortcut_hint = "⌘↩".to_owned();
    ResultItem {
        id: format!("pane:{target}"),
        title: format!("{target} · {}", pane.window_name),
        subtitle: format!("{} — {}", pane.command, pane.path),
        icon_key: "terminal".to_owned(),
        badge: pane.is_current().then(|| "active".to_owned()),
        path: pane.path.starts_with('/').then(|| pane.path.clone()),
        preview_text: None,
        autocomplete: Some(browse),
        score,
        primary_action: primary,
        secondary_actions: vec![
            switch,
            action_open_path("open", pane.path.clone()),
            action_reveal("reveal", pane.path.clone()),
            copy,
        ],
        control: None,
    }
}

fn browse_query(path: &str) -> String {
    if path.ends_with('/') {
        path.to_owned()
    } else {
        format!("{path}/")
    }
}

fn is_no_server(err: &str) -> bool {
    let lowered = err.to_ascii_lowercase();
    lowered.contains("no server running")
        || lowered.contains("error connecting to")
        || lowered.contains("no sessions")
}

fn no_server_item() -> ResultItem {
    let mut copy = action_copy("copy-command", "tmux new -s main");
    copy.label = "Copy `tmux new -s main`".to_owned();
    ResultItem {
        id: "tmux:no-server".to_owned(),
        title: "No tmux server is running".to_owned(),
        subtitle: "Start tmux in a terminal to list its sessions and panes here".to_owned(),
        icon_key: "terminal".to_owned(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: copy,
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub(crate) fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if action_id != SWITCH_ACTION {
        return Err(format!("unsupported tmux action `{action_id}`"));
    }
    let target = valid_target(payload)?;
    run_ok(
        host,
        "tmux",
        &["switch-client", "-t", target],
        QUERY_TIMEOUT_MS,
    )?;
    let mut outcome = outcome_toast(format!("Switched tmux to {target}"));
    outcome.close_launcher = true;
    Ok(outcome)
}

/// `session:window.pane` without option-looking or control characters.
pub(crate) fn valid_target(payload: &str) -> Result<&str, String> {
    let target = payload.trim();
    let valid = !target.is_empty()
        && !target.starts_with('-')
        && target.contains(':')
        && !target.chars().any(char::is_control);
    if valid {
        Ok(target)
    } else {
        Err("invalid tmux pane target".to_owned())
    }
}
