//! Process list and terminate/kill actions.

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, HostOs, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "kill-process",
    name: "Kill Process",
    description: "Find and terminate running processes",
    trigger: "kill",
    icon_key: "process",
    accent_hex: "#FF453A",
    category: "System",
    placeholder: "Search processes",
    debounce_ms: 80,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProcessRow {
    pub pid: u32,
    pub cpu: String,
    pub rss_kb: u64,
    pub command: String,
}

#[derive(Clone, Default)]
pub(crate) struct KillProcessPlugin;

impl KillProcessPlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let output = match util::run_command(&ps_command(), cancel).await {
            Ok(output) => output,
            Err(_) => return Vec::new(),
        };
        if cancel.is_cancelled() {
            return Vec::new();
        }
        if !output.ok {
            return vec![guide_item("Unable to list processes", &output.stderr)];
        }
        let rows = parse_ps_output(&output.stdout);
        items_from_processes(&rows, util::search_text(ctx))
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let pid: u32 = payload
            .trim()
            .parse()
            .map_err(|_| anyhow::anyhow!("invalid pid"))?;
        if pid <= 1 {
            anyhow::bail!("refusing to signal pid {pid}");
        }
        let force = match action_id {
            "term" => false,
            "kill" => true,
            other => anyhow::bail!("unsupported kill action `{other}`"),
        };
        let command = signal_command(pid, force);
        let output = util::run_command(&command, cancel).await?;
        if !output.ok {
            return Err(util::command_error(&command.program, &output));
        }
        let signal = if force { "SIGKILL" } else { "SIGTERM" };
        Ok(util::outcome(format!("Sent {signal} to {pid}"), true))
    }
}

impl BuiltinPlugin for KillProcessPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

pub(crate) fn ps_command() -> ShellCommand {
    ShellCommand::new("ps", ["-axo", "pid=,pcpu=,pmem=,rss=,comm="])
}

pub(crate) fn signal_command(pid: u32, force: bool) -> ShellCommand {
    let pid_text = pid.to_string();
    match util::host_os() {
        HostOs::Windows => {
            if force {
                ShellCommand::new("taskkill", ["/F", "/PID", pid_text.as_str()])
            } else {
                ShellCommand::new("taskkill", ["/PID", pid_text.as_str()])
            }
        }
        HostOs::Macos | HostOs::Linux => {
            let signal = if force { "-KILL" } else { "-TERM" };
            ShellCommand::new("kill", [signal, pid_text.as_str()])
        }
    }
}

pub(crate) fn parse_ps_output(text: &str) -> Vec<ProcessRow> {
    let mut rows: Vec<ProcessRow> = text.lines().filter_map(parse_ps_line).collect();
    rows.sort_by(|left, right| {
        cpu_value(&right.cpu)
            .total_cmp(&cpu_value(&left.cpu))
            .then(right.rss_kb.cmp(&left.rss_kb))
            .then(left.pid.cmp(&right.pid))
    });
    rows
}

pub(crate) fn parse_ps_line(line: &str) -> Option<ProcessRow> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let mut parts = line.split_whitespace();
    let pid = parts.next()?.parse::<u32>().ok()?;
    let cpu = parts.next()?.to_owned();
    let _pmem = parts.next()?;
    let rss_kb = parts.next()?.parse::<u64>().ok()?;
    let command = parts.collect::<Vec<_>>().join(" ");
    if command.is_empty() {
        return None;
    }
    Some(ProcessRow {
        pid,
        cpu,
        rss_kb,
        command,
    })
}

fn cpu_value(cpu: &str) -> f64 {
    cpu.parse::<f64>().unwrap_or(0.0)
}

pub(crate) fn process_basename(command: &str) -> String {
    std::path::Path::new(command)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| command.to_owned())
}

pub(crate) fn process_subtitle(row: &ProcessRow) -> String {
    let mb = row.rss_kb / 1024;
    format!("PID {} · {mb} MB · {}% CPU", row.pid, row.cpu)
}

pub(crate) fn items_from_processes(rows: &[ProcessRow], query: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for row in rows {
        let title = process_basename(&row.command);
        let pid = row.pid.to_string();
        let Some(score) = scorer.score(&[title.as_str(), row.command.as_str(), pid.as_str()])
        else {
            continue;
        };
        items.push(util::draft_item(ItemDraft {
            id: format!("kill-process:{pid}"),
            title,
            subtitle: process_subtitle(row),
            kind: ItemKind::SystemCommand,
            icon_key: "process".to_owned(),
            path: None,
            preview_text: None,
            badge: Some("SIGTERM".to_owned()),
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: "kill-process".to_owned(),
                action_id: "term".to_owned(),
                payload: pid.clone(),
            },
            secondary: vec![util::named(
                "force-kill",
                "Force Kill (SIGKILL)",
                "⌘⌫",
                ItemAction::ExecutePlugin {
                    plugin_id: "kill-process".to_owned(),
                    action_id: "kill".to_owned(),
                    payload: pid,
                },
            )],
        }));
    }
    items
}

fn guide_item(title: &str, detail: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: "kill-process:error".to_owned(),
        title: title.to_owned(),
        subtitle: util::truncate_chars(detail.trim(), 160),
        kind: ItemKind::SystemCommand,
        icon_key: "process".to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::CopyText {
            text: title.to_owned(),
        },
        secondary: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sorts_and_formats_ps_rows() {
        let sample = "\
  1234  12.4   3.1 250880 /Applications/Foo.app/Contents/MacOS/Foo
    50   1.0   0.2   1024 sshd
    99  80.0   0.1   2048 other bin
";
        let rows = parse_ps_output(sample);
        assert_eq!(rows[0].pid, 99);
        assert_eq!(rows[1].pid, 1234);
        assert_eq!(rows[2].pid, 50);
        let foo = rows.iter().find(|row| row.pid == 1234).unwrap();
        assert_eq!(process_basename(&foo.command), "Foo");
        assert_eq!(process_subtitle(foo), "PID 1234 · 245 MB · 12.4% CPU");
        let items = items_from_processes(&rows, "foo");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].badge.as_deref(), Some("SIGTERM"));
        assert!(matches!(
            &items[0].primary_action,
            ItemAction::ExecutePlugin { action_id, payload, .. }
                if action_id == "term" && payload == "1234"
        ));
        assert_eq!(items[0].secondary_actions[0].label, "Force Kill (SIGKILL)");
        let command = signal_command(1234, true);
        if cfg!(windows) {
            assert_eq!(command.program, "taskkill");
        } else {
            assert_eq!(command.args, ["-KILL", "1234"]);
        }
    }

    #[tokio::test]
    async fn execute_refuses_system_pids_invalid_input_and_unknown_actions() {
        let plugin = KillProcessPlugin::new();
        let cancel = CancellationToken::new();

        for forbidden in ["0", "1"] {
            let err = plugin
                .run_execute("term", forbidden, &cancel)
                .await
                .expect_err("system pid must be refused");
            assert!(
                err.to_string().contains("refusing to signal pid"),
                "{err:#}"
            );
        }
        for invalid in ["", "-5", "abc", "999999999999"] {
            let err = plugin
                .run_execute("term", invalid, &cancel)
                .await
                .expect_err("invalid pid must be refused");
            assert!(err.to_string().contains("invalid pid"), "{err:#}");
        }
        let err = plugin
            .run_execute("pause", "1234", &cancel)
            .await
            .expect_err("unknown action must fail");
        assert!(
            err.to_string().contains("unsupported kill action"),
            "{err:#}"
        );

        let canceled = CancellationToken::new();
        canceled.cancel();
        let err = plugin
            .run_execute("term", "1234", &canceled)
            .await
            .expect_err("canceled call must fail");
        assert!(err.to_string().contains("cancelled"), "{err:#}");

        let term = signal_command(1234, false);
        if cfg!(windows) {
            assert_eq!(term.args, ["/PID", "1234"]);
        } else {
            assert_eq!(term.args, ["-TERM", "1234"]);
        }
    }
}
