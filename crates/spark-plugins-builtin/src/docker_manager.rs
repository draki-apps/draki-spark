//! Docker, OrbStack, and Podman manager (`dk`).
//!
//! Container and image targets are validated before they reach a CLI argument
//! list. Interactive commands are handed to a terminal as argv, never via a
//! shell string we construct with string concatenation.

use std::path::{Path, PathBuf};

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, HostOs, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "docker-manager",
    name: "Docker",
    description: "Manage containers, images, shell exec, and quick runs",
    trigger: "dk",
    icon_key: "terminal",
    accent_hex: "#0EA5E9",
    category: "Developer",
    placeholder: "Containers, or `img <name>` to search & run images",
    debounce_ms: 120,
};

const CONTAINER_FORMAT: &str =
    "{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.State}}\t{{.Status}}\t{{.Ports}}";
const IMAGE_FORMAT: &str = "{{.ID}}\t{{.Repository}}\t{{.Tag}}\t{{.Size}}\t{{.CreatedSince}}";
const GLOBAL_QUERIES: &[&str] = &[
    "docker",
    "容器",
    "镜像",
    "docker ps",
    "docker img",
    "orbstack",
    "podman",
];
const RUNNING_SCORE: i64 = 3_000_000;
const PAUSED_SCORE: i64 = 2_000_000;
const EXITED_SCORE: i64 = 1_000_000;
const IMAGE_SCORE: i64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DockerView {
    Containers,
    Images,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DockerQuery {
    pub view: DockerView,
    pub filter: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContainerRow {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImageRow {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
    pub created: String,
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActionPlan {
    pub close_launcher: bool,
    pub toast: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MacTerminal {
    ITerm2,
    Ghostty,
    TerminalApp,
}

#[derive(Clone, Default)]
pub(crate) struct DockerManagerPlugin;

impl DockerManagerPlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn matches_global_query(query: &str) -> bool {
        let normalized = normalize_global(query);
        !normalized.is_empty()
            && GLOBAL_QUERIES
                .iter()
                .any(|candidate| *candidate == normalized)
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let parsed = query_from_context(ctx);
        let Some(cli) = find_container_cli() else {
            return vec![guide_item(
                "Docker CLI not found — install Docker, OrbStack, or Podman",
                "Install Docker Desktop, OrbStack, Colima, Rancher Desktop, or Podman, then start the engine. Spark looks for `docker` on PATH and falls back to `podman`.",
            )];
        };
        let cli_name = cli_display(&cli);
        let command = match parsed.view {
            DockerView::Containers => container_list_command(&cli),
            DockerView::Images => image_list_command(&cli),
        };
        let output = match util::run_command(&command, cancel).await {
            Ok(output) => output,
            Err(err) => {
                if cancel.is_cancelled() || err.to_string().contains("cancelled") {
                    return Vec::new();
                }
                return vec![guide_item(
                    &format!("{cli_name} could not be started"),
                    &err.to_string(),
                )];
            }
        };
        if cancel.is_cancelled() {
            return Vec::new();
        }
        if !output.ok {
            return vec![daemon_guide(&cli_name, &output.stderr)];
        }
        match parsed.view {
            DockerView::Containers => container_items(
                &parse_container_listing(&output.stdout),
                &parsed.filter,
                &cli_name,
            ),
            DockerView::Images => image_items(
                &parse_image_listing(&output.stdout),
                &parsed.filter,
                &cli_name,
            ),
        }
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
        let target = payload.trim();
        let plan = plan_action(action_id, target)?;
        let Some(cli) = find_container_cli() else {
            anyhow::bail!(
                "container CLI not found — install Docker, OrbStack, or Podman and start the engine"
            );
        };
        if plan.close_launcher {
            let mut argv = Vec::with_capacity(plan.args.len() + 1);
            argv.push(cli_program_string(&cli));
            argv.extend(plan.args.iter().cloned());
            let command = launch_command_for_host(&argv, cancel).await?;
            util::spawn_detached(&command, cancel).await?;
        } else {
            let command = ShellCommand::new(&cli, plan.args.iter().cloned());
            let output = util::run_command(&command, cancel).await?;
            if !output.ok {
                return Err(util::command_error(&cli_display(&cli), &output));
            }
        }
        Ok(util::outcome(plan.toast, plan.close_launcher))
    }
}

impl BuiltinPlugin for DockerManagerPlugin {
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

pub fn matches_global_query(query: &str) -> bool {
    DockerManagerPlugin::matches_global_query(query)
}

pub(crate) fn parse_docker_query(text: &str) -> DockerQuery {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return DockerQuery {
            view: DockerView::Containers,
            filter: String::new(),
        };
    }
    let (head, rest) = split_head(trimmed);
    match head.to_ascii_lowercase().as_str() {
        "ps" => DockerQuery {
            view: DockerView::Containers,
            filter: rest.trim().to_owned(),
        },
        "img" | "image" | "images" => DockerQuery {
            view: DockerView::Images,
            filter: rest.trim().to_owned(),
        },
        _ => DockerQuery {
            view: DockerView::Containers,
            filter: trimmed.to_owned(),
        },
    }
}

pub(crate) fn container_list_command(program: &Path) -> ShellCommand {
    ShellCommand::new(
        program,
        ["ps", "-a", "--no-trunc", "--format", CONTAINER_FORMAT],
    )
}

pub(crate) fn image_list_command(program: &Path) -> ShellCommand {
    ShellCommand::new(program, ["images", "--format", IMAGE_FORMAT])
}

pub(crate) fn parse_container_listing(text: &str) -> Vec<ContainerRow> {
    text.lines().filter_map(parse_container_line).collect()
}

pub(crate) fn parse_image_listing(text: &str) -> Vec<ImageRow> {
    text.lines().filter_map(parse_image_line).collect()
}

pub(crate) fn container_items(
    rows: &[ContainerRow],
    filter: &str,
    cli_name: &str,
) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(filter);
    let mut matched = Vec::new();
    for row in rows {
        let short = short_id(&row.id);
        let ports = mapped_port_summary(&row.ports);
        if scorer
            .score(&[
                row.name.as_str(),
                row.image.as_str(),
                row.id.as_str(),
                short.as_str(),
                row.status.as_str(),
                row.state.as_str(),
                ports.as_str(),
            ])
            .is_some()
        {
            matched.push(row);
        }
    }
    matched.sort_by_key(|row| state_rank(&row.state));
    let mut seen = [0usize; 3];
    let mut items = Vec::with_capacity(matched.len());
    for row in matched {
        let rank = usize::from(state_rank(&row.state));
        let offset = seen[rank];
        seen[rank] += 1;
        let base = match rank {
            0 => RUNNING_SCORE,
            1 => PAUSED_SCORE,
            _ => EXITED_SCORE,
        };
        items.push(container_item(row, cli_name, base - offset as i64));
    }
    if items.is_empty() {
        items.push(empty_view_item(DockerView::Containers, filter));
    }
    items
}

pub(crate) fn image_items(rows: &[ImageRow], filter: &str, cli_name: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(filter);
    let mut items = Vec::new();
    for row in rows {
        let short = short_id(&row.id);
        if scorer
            .score(&[
                row.reference.as_str(),
                row.repository.as_str(),
                row.tag.as_str(),
                row.id.as_str(),
                short.as_str(),
            ])
            .is_none()
        {
            continue;
        }
        let score = IMAGE_SCORE - items.len() as i64;
        items.push(image_item(row, cli_name, score));
    }
    if items.is_empty() {
        items.push(empty_view_item(DockerView::Images, filter));
    }
    items
}

pub(crate) fn plan_action(action_id: &str, target: &str) -> anyhow::Result<ActionPlan> {
    let interactive = matches!(action_id, "exec" | "logs" | "run-image");
    let image_target = matches!(action_id, "run-image" | "rmi");
    if image_target {
        if !is_image_reference(target) {
            anyhow::bail!("invalid image reference");
        }
    } else if !is_container_target(target) {
        anyhow::bail!("invalid container id");
    }
    let (toast, args) = match action_id {
        "exec" => (
            format!("Opened shell in {target}"),
            vec!["exec", "-it", target, "sh"],
        ),
        "logs" => (
            format!("Streaming logs for {target}"),
            vec!["logs", "-f", target],
        ),
        "run-image" => (
            format!("Running {target}"),
            vec!["run", "--rm", "-it", target, "sh"],
        ),
        "start" => (format!("Started container {target}"), vec!["start", target]),
        "stop" => (format!("Stopped container {target}"), vec!["stop", target]),
        "restart" => (
            format!("Restarted container {target}"),
            vec!["restart", target],
        ),
        "rm" => (format!("Removed container {target}"), vec!["rm", target]),
        "rm-force" => (
            format!("Force removed container {target}"),
            vec!["rm", "-f", target],
        ),
        "rmi" => (format!("Removed image {target}"), vec!["rmi", target]),
        other => anyhow::bail!("unsupported docker action `{other}`"),
    };
    Ok(ActionPlan {
        close_launcher: interactive,
        toast,
        args: args.into_iter().map(str::to_owned).collect(),
    })
}

pub(crate) fn is_container_target(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

pub(crate) fn is_image_reference(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '/' | ':' | '@' | '-'))
}

pub(crate) fn mapped_port_summary(raw: &str) -> String {
    let mut seen = Vec::new();
    for part in raw.split(',') {
        let Some((host_side, container_side)) = part.trim().split_once("->") else {
            continue;
        };
        let Some(host_port) = host_side.rsplit(':').next().map(str::trim) else {
            continue;
        };
        let container_port = container_side.split('/').next().unwrap_or("").trim();
        if !is_port(host_port) || !is_port(container_port) {
            continue;
        }
        let summary = format!(":{host_port}→{container_port}");
        if !seen.iter().any(|existing| existing == &summary) {
            seen.push(summary);
        }
    }
    seen.join(", ")
}

pub(crate) fn shell_join(args: &[String]) -> anyhow::Result<String> {
    if args.is_empty()
        || args.iter().any(|arg| {
            arg.is_empty()
                || arg
                    .chars()
                    .any(|ch| ch.is_control() || ch == '\u{2028}' || ch == '\u{2029}')
        })
    {
        anyhow::bail!("refusing to launch a terminal command with unsafe arguments");
    }
    Ok(args
        .iter()
        .map(|arg| shell_single_quote(arg))
        .collect::<Vec<_>>()
        .join(" "))
}

pub(crate) fn shell_single_quote(arg: &str) -> String {
    let mut quoted = String::from("'");
    for ch in arg.chars() {
        if ch == '\'' {
            quoted.push_str("'\\''");
        } else {
            quoted.push(ch);
        }
    }
    quoted.push('\'');
    quoted
}

pub(crate) fn applescript_string(value: &str) -> String {
    let mut escaped = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' | '\r' => escaped.push(' '),
            _ => escaped.push(ch),
        }
    }
    escaped.push('"');
    escaped
}

pub(crate) fn macos_terminal_command(
    terminal: MacTerminal,
    cli_argv: &[String],
) -> anyhow::Result<ShellCommand> {
    let shell_line = shell_join(cli_argv)?;
    let script = match terminal {
        MacTerminal::TerminalApp => format!(
            "tell application \"Terminal\"\nactivate\ndo script {}\nend tell",
            applescript_string(&shell_line)
        ),
        MacTerminal::ITerm2 => format!(
            "tell application \"iTerm2\"\nactivate\ncreate window with default profile command {}\nend tell",
            applescript_string(&shell_line)
        ),
        MacTerminal::Ghostty => format!(
            "tell application \"Ghostty\"\nactivate\nset cfg to new surface configuration\nset command of cfg to {}\nnew window with configuration cfg\nend tell",
            applescript_string(&shell_line)
        ),
    };
    Ok(ShellCommand::new("osascript", ["-e", script.as_str()]))
}

pub(crate) fn linux_terminal_command(program: &str, cli_argv: &[String]) -> ShellCommand {
    let mut args = Vec::with_capacity(cli_argv.len() + 1);
    args.push(linux_command_flag(program).to_owned());
    args.extend(cli_argv.iter().cloned());
    ShellCommand::new(program, args)
}

pub(crate) fn windows_terminal_command(use_wt: bool, cli_argv: &[String]) -> ShellCommand {
    if use_wt {
        return ShellCommand::new("wt", cli_argv.iter().cloned());
    }
    let mut args = vec!["/C".to_owned(), "start".to_owned(), String::new()];
    args.extend(cli_argv.iter().cloned());
    ShellCommand::new("cmd", args)
}

pub(crate) fn pick_linux_terminal(
    env_terminal: Option<&str>,
    exists: impl Fn(&str) -> bool,
) -> String {
    if let Some(terminal) = env_terminal
        .map(str::trim)
        .filter(|value| is_safe_program(value))
    {
        let base = executable_basename(terminal);
        if exists(terminal) || exists(base) {
            return terminal.to_owned();
        }
    }
    for candidate in ["x-terminal-emulator", "gnome-terminal", "konsole", "xterm"] {
        if exists(candidate) {
            return candidate.to_owned();
        }
    }
    "xterm".to_owned()
}

pub(crate) fn image_reference(id: &str, repository: &str, tag: &str) -> Option<String> {
    if !is_named(repository) {
        return None;
    }
    if is_named(tag) {
        let reference = format!("{repository}:{tag}");
        return is_image_reference(&reference).then_some(reference);
    }
    let reference = normalize_image_id(id);
    is_image_reference(&reference).then_some(reference)
}

fn query_from_context(ctx: &QueryContext) -> DockerQuery {
    let text = util::search_text(ctx);
    if util::normalized_trigger(ctx).is_none() && matches_global_query(text) {
        return global_docker_query(text);
    }
    parse_docker_query(text)
}

fn global_docker_query(text: &str) -> DockerQuery {
    let normalized = normalize_global(text);
    let view = if normalized == "镜像" || normalized == "docker img" {
        DockerView::Images
    } else {
        DockerView::Containers
    };
    DockerQuery {
        view,
        filter: String::new(),
    }
}

fn normalize_global(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn split_head(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace).unwrap_or((text, ""))
}

fn find_container_cli() -> Option<PathBuf> {
    let extra = extra_cli_dirs();
    if let Some(docker) = util::find_executable(&["docker"], &extra, &[]) {
        return Some(docker);
    }
    util::find_executable(&["podman"], &extra, &[])
}

fn extra_cli_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/opt/podman/bin"),
        PathBuf::from("/opt/local/bin"),
        PathBuf::from("/Applications/Docker.app/Contents/Resources/bin"),
        PathBuf::from("/Applications/OrbStack.app/Contents/Resources/bin"),
    ];
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".orbstack/bin"));
        dirs.push(home.join(".docker/bin"));
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join("bin"));
    }
    dirs
}

fn parse_container_line(line: &str) -> Option<ContainerRow> {
    let fields = split_fields(line)?;
    if fields.len() < 6 {
        return None;
    }
    let id = fields[0].trim();
    let name = fields[1].trim();
    if id.is_empty() || name.is_empty() || id.eq_ignore_ascii_case("container id") {
        return None;
    }
    Some(ContainerRow {
        id: id.to_owned(),
        name: name.to_owned(),
        image: fields[2].trim().to_owned(),
        state: fields[3].trim().to_owned(),
        status: fields[4].trim().to_owned(),
        ports: fields[5..].join("\t").trim().to_owned(),
    })
}

fn parse_image_line(line: &str) -> Option<ImageRow> {
    let fields = split_fields(line)?;
    if fields.len() < 5 {
        return None;
    }
    let id = fields[0].trim();
    let repository = fields[1].trim();
    let tag = fields[2].trim();
    if id.is_empty() || id.eq_ignore_ascii_case("image id") {
        return None;
    }
    let reference = image_reference(id, repository, tag)?;
    Some(ImageRow {
        id: id.to_owned(),
        repository: repository.to_owned(),
        tag: tag.to_owned(),
        size: fields[3].trim().to_owned(),
        created: fields[4].trim().to_owned(),
        reference,
    })
}

fn split_fields(line: &str) -> Option<Vec<String>> {
    // Preserve trailing tabs so an empty ports column still counts as a field.
    let line = line.trim_end_matches(['\r', '\n']).trim_matches(' ');
    if line.is_empty() {
        return None;
    }
    let fields: Vec<String> = if line.contains('\t') {
        line.split('\t')
            .map(|field| field.trim().to_owned())
            .collect()
    } else if line.contains("\\t") {
        line.split("\\t")
            .map(|field| field.trim().to_owned())
            .collect()
    } else {
        return None;
    };
    Some(fields)
}

fn container_item(row: &ContainerRow, cli_name: &str, score: i64) -> SearchItem {
    let target = action_target(row);
    let ports = mapped_port_summary(&row.ports);
    let running = is_running(&row.state);
    let primary_id = if running { "exec" } else { "start" };
    let primary = execute_action(primary_id, &target);
    let secondary = if running {
        vec![
            named_execute("stop", "Stop Container", "⌘.", &target),
            named_execute("restart", "Restart Container", "⇧⌘R", &target),
            named_execute("logs", "Stream Logs in Terminal", "⌘L", &target),
            util::named(
                "copy-id",
                "Copy Container ID",
                "⌘C",
                ItemAction::CopyText {
                    text: row.id.clone(),
                },
            ),
            named_execute("rm-force", "Force Remove", "⌘⌫", &target),
        ]
    } else {
        vec![
            named_execute("rm", "Remove Container", "⌘⌫", &target),
            named_execute("logs", "Stream Logs in Terminal", "⌘L", &target),
            util::named(
                "copy-id",
                "Copy Container ID",
                "⌘C",
                ItemAction::CopyText {
                    text: row.id.clone(),
                },
            ),
        ]
    };
    util::draft_item(ItemDraft {
        id: format!("docker-manager:container:{}", short_id(&row.id)),
        title: row.name.clone(),
        subtitle: container_subtitle(row, &ports),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: Some(container_preview(row, cli_name, &target, &ports)),
        badge: Some(state_badge(&row.state)),
        score,
        primary,
        secondary,
    })
}

fn image_item(row: &ImageRow, cli_name: &str, score: i64) -> SearchItem {
    let reference = row.reference.clone();
    let run_command = display_command(cli_name, &["run", "--rm", "-it", reference.as_str(), "sh"]);
    util::draft_item(ItemDraft {
        id: format!("docker-manager:image:{}", short_id(&row.id)),
        title: image_title(row),
        subtitle: image_subtitle(row),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: Some(image_preview(row, cli_name, &run_command)),
        badge: (!row.size.is_empty()).then(|| row.size.clone()),
        score,
        primary: execute_action("run-image", &reference),
        secondary: vec![
            util::named(
                "copy-image",
                "Copy Image Name",
                "⌘C",
                ItemAction::CopyText {
                    text: reference.clone(),
                },
            ),
            util::named(
                "copy-run",
                "Copy docker run Command",
                "⇧⌘C",
                ItemAction::CopyText { text: run_command },
            ),
            named_execute("rmi", "Remove Image", "⌘⌫", &reference),
        ],
    })
}

fn container_subtitle(row: &ContainerRow, ports: &str) -> String {
    let image = if row.image.is_empty() {
        "unknown"
    } else {
        row.image.as_str()
    };
    let status = if row.status.is_empty() {
        row.state.as_str()
    } else {
        row.status.as_str()
    };
    if ports.is_empty() {
        format!("{image} · {status}")
    } else {
        format!("{image} · {status} · {ports}")
    }
}

fn container_preview(row: &ContainerRow, cli_name: &str, target: &str, ports: &str) -> String {
    let ports_line = if ports.is_empty() {
        "—".to_owned()
    } else {
        ports.to_owned()
    };
    let commands = if is_running(&row.state) {
        format!(
            "{cli} exec -it {target} sh\n{cli} logs -f {target}\n{cli} stop {target}\n{cli} restart {target}",
            cli = cli_name
        )
    } else {
        format!(
            "{cli} start {target}\n{cli} logs -f {target}\n{cli} rm {target}",
            cli = cli_name
        )
    };
    format!(
        "**{name}**\n\n\
         - **Container:** {name}\n\
         - **Short ID:** {short}\n\
         - **Image:** {image}\n\
         - **State:** {state}\n\
         - **Status:** {status}\n\
         - **Ports:** {ports_line}\n\n\
         **Commands**\n\
         ```\n\
         {commands}\n\
         ```",
        name = row.name,
        short = short_id(&row.id),
        image = if row.image.is_empty() {
            "unknown"
        } else {
            row.image.as_str()
        },
        state = state_badge(&row.state),
        status = if row.status.is_empty() {
            row.state.as_str()
        } else {
            row.status.as_str()
        },
    )
}

fn image_preview(row: &ImageRow, _cli_name: &str, run_command: &str) -> String {
    format!(
        "**{title}**\n\n\
         - **Image:** {reference}\n\
         - **ID:** {short}\n\
         - **Size:** {size}\n\
         - **Created:** {created}\n\n\
         **Command**\n\
         ```\n\
         {run_command}\n\
         ```",
        title = image_title(row),
        reference = row.reference,
        short = short_id(&row.id),
        size = if row.size.is_empty() {
            "unknown"
        } else {
            row.size.as_str()
        },
        created = if row.created.is_empty() {
            "unknown"
        } else {
            row.created.as_str()
        },
    )
}

fn image_title(row: &ImageRow) -> String {
    if is_named(&row.repository) && is_named(&row.tag) {
        format!("{}:{}", row.repository, row.tag)
    } else if is_named(&row.repository) {
        row.repository.clone()
    } else {
        short_id(&row.id)
    }
}

fn image_subtitle(row: &ImageRow) -> String {
    let created = row.created.trim();
    if created.is_empty() {
        short_id(&row.id)
    } else {
        format!("{created} · {}", short_id(&row.id))
    }
}

fn empty_view_item(view: DockerView, filter: &str) -> SearchItem {
    let (title, subtitle) = if filter.trim().is_empty() {
        match view {
            DockerView::Containers => (
                "No containers",
                "Nothing is installed yet. Try `dk img alpine` to run an image.",
            ),
            DockerView::Images => (
                "No images",
                "Pull or build an image, then run it from here.",
            ),
        }
    } else {
        match view {
            DockerView::Containers => ("No matching containers", "Try another name, image, or id."),
            DockerView::Images => ("No matching images", "Try another repository, tag, or id."),
        }
    };
    guide_item(title, subtitle)
}

fn action_target(row: &ContainerRow) -> String {
    if is_container_target(&row.name) {
        return row.name.clone();
    }
    let id = normalize_image_id(&row.id);
    if is_container_target(&id) {
        return id;
    }
    short_id(&row.id)
}

fn execute_action(action_id: &str, target: &str) -> ItemAction {
    ItemAction::ExecutePlugin {
        plugin_id: META.id.to_owned(),
        action_id: action_id.to_owned(),
        payload: target.to_owned(),
    }
}

fn named_execute(
    action_id: &str,
    label: &str,
    shortcut: &str,
    target: &str,
) -> spark_core::NamedAction {
    util::named(
        action_id,
        label,
        shortcut,
        execute_action(action_id, target),
    )
}

fn display_command(cli_name: &str, args: &[&str]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(cli_name.to_owned());
    parts.extend(args.iter().map(|arg| (*arg).to_owned()));
    parts.join(" ")
}

fn is_running(state: &str) -> bool {
    state.trim().eq_ignore_ascii_case("running")
}

fn state_rank(state: &str) -> u8 {
    match state.trim().to_ascii_lowercase().as_str() {
        "running" => 0,
        "paused" | "restarting" => 1,
        _ => 2,
    }
}

fn state_badge(state: &str) -> String {
    match state.trim().to_ascii_lowercase().as_str() {
        "running" => "Running".to_owned(),
        "paused" => "Paused".to_owned(),
        "exited" | "dead" | "removing" => "Exited".to_owned(),
        "restarting" => "Restarting".to_owned(),
        "created" => "Created".to_owned(),
        "" => "Exited".to_owned(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => "Exited".to_owned(),
            }
        }
    }
}

fn is_named(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed != "<none>"
}

fn is_port(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit())
}

fn short_id(id: &str) -> String {
    normalize_image_id(id).chars().take(12).collect()
}

fn normalize_image_id(id: &str) -> String {
    id.trim()
        .strip_prefix("sha256:")
        .unwrap_or(id.trim())
        .to_owned()
}

fn cli_display(path: &Path) -> String {
    let full = path.to_string_lossy();
    let name = executable_basename(&full);
    name.strip_suffix(".exe")
        .unwrap_or(name)
        .to_ascii_lowercase()
}

fn cli_program_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn executable_basename(program: &str) -> &str {
    program.rsplit(['/', '\\']).next().unwrap_or(program)
}

fn linux_command_flag(program: &str) -> &'static str {
    let name = executable_basename(program);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    if name == "gnome-terminal" { "--" } else { "-e" }
}

fn is_safe_program(value: &str) -> bool {
    !value.is_empty()
        && !value.contains("..")
        && value.chars().all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '/' | '.' | '_' | '-' | '+' | '\\' | ':')
        })
}

async fn launch_command_for_host(
    cli_argv: &[String],
    cancel: &CancellationToken,
) -> anyhow::Result<ShellCommand> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    match util::host_os() {
        HostOs::Macos => macos_terminal_command(preferred_mac_terminal(cancel).await?, cli_argv),
        HostOs::Linux => Ok(linux_terminal_command(&linux_terminal_from_env(), cli_argv)),
        HostOs::Windows => Ok(windows_terminal_command(find_wt(), cli_argv)),
    }
}

async fn preferred_mac_terminal(cancel: &CancellationToken) -> anyhow::Result<MacTerminal> {
    if process_running("iTerm2", cancel).await? || process_running("iTerm", cancel).await? {
        return Ok(MacTerminal::ITerm2);
    }
    if process_running("ghostty", cancel).await? || process_running("Ghostty", cancel).await? {
        return Ok(MacTerminal::Ghostty);
    }
    Ok(MacTerminal::TerminalApp)
}

async fn process_running(name: &str, cancel: &CancellationToken) -> anyhow::Result<bool> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    match util::run_command(&ShellCommand::new("/usr/bin/pgrep", ["-x", name]), cancel).await {
        Ok(output) => Ok(output.ok),
        Err(err) if cancel.is_cancelled() || err.to_string().contains("cancelled") => Err(err),
        Err(_) => Ok(false),
    }
}

fn linux_terminal_from_env() -> String {
    let env_terminal = std::env::var("TERMINAL").ok();
    pick_linux_terminal(env_terminal.as_deref(), program_exists)
}

fn program_exists(name: &str) -> bool {
    let path = Path::new(name);
    if name.contains('/') || name.contains('\\') {
        util::is_executable(path)
    } else {
        util::find_executable(&[name], &[], &[]).is_some()
    }
}

fn find_wt() -> bool {
    util::find_executable(&["wt"], &[], &[]).is_some()
}

fn daemon_guide(cli_name: &str, stderr: &str) -> SearchItem {
    let detail = stderr.trim();
    let lowered = detail.to_ascii_lowercase();
    let title = if lowered.contains("cannot connect")
        || lowered.contains("daemon")
        || lowered.contains("not running")
        || lowered.contains("connection refused")
    {
        format!("{cli_name} is not running — start Docker, OrbStack, or Podman")
    } else if detail.is_empty() {
        format!("{cli_name} failed — start the engine and try again")
    } else {
        format!("{cli_name} failed — check the engine and try again")
    };
    let subtitle = if detail.is_empty() {
        "The engine did not return any details.".to_owned()
    } else {
        util::truncate_chars(detail, 180)
    };
    guide_item(&title, &subtitle)
}

fn guide_item(title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: "docker-manager:guide".to_owned(),
        title: title.to_owned(),
        subtitle: util::truncate_chars(subtitle.trim(), 180),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: Some(format!("**{title}**\n\n{subtitle}")),
        badge: Some("Docker".to_owned()),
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

    fn args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    fn container(
        id: &str,
        name: &str,
        image: &str,
        state: &str,
        status: &str,
        ports: &str,
    ) -> ContainerRow {
        ContainerRow {
            id: id.to_owned(),
            name: name.to_owned(),
            image: image.to_owned(),
            state: state.to_owned(),
            status: status.to_owned(),
            ports: ports.to_owned(),
        }
    }

    fn execute_id(action: &ItemAction) -> Option<(&str, &str)> {
        match action {
            ItemAction::ExecutePlugin {
                action_id, payload, ..
            } => Some((action_id.as_str(), payload.as_str())),
            _ => None,
        }
    }

    fn secondary_ids(item: &SearchItem) -> Vec<&str> {
        item.secondary_actions
            .iter()
            .filter_map(|action| execute_id(&action.action).map(|(id, _)| id))
            .collect()
    }

    #[test]
    fn parses_container_listing_ports_and_sorts_running_first() {
        let listing = "\
ffffdeadbeef\tbatch\tpython:3.12\texited\tExited (1) 4 days ago\t\n\
cccccccccccc\tpg\tpostgres:16\tpaused\tUp 10 minutes (Paused)\t0.0.0.0:5432->5432/tcp\n\
aaaaaaaaaaaa\tweb\tnginx:1.27\trunning\tUp 3 hours\t0.0.0.0:8080->80/tcp, :::8080->80/tcp, 0.0.0.0:8443->443/tcp, 80/tcp\n\
dddddddddddd\tretry\tredis:7\trestarting\tRestarting (1) 2 seconds ago\t\n";
        let rows = parse_container_listing(listing);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[2].name, "web");
        assert_eq!(mapped_port_summary(&rows[2].ports), ":8080→80, :8443→443");
        assert_eq!(mapped_port_summary(&rows[0].ports), "");
        assert_eq!(mapped_port_summary("80/tcp"), "");

        let items = container_items(&rows, "", "docker");
        assert_eq!(
            items
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            ["web", "pg", "retry", "batch"]
        );
        assert!(items[0].score > items[1].score);
        assert!(items[2].score > items[3].score);
        assert_eq!(items[0].badge.as_deref(), Some("Running"));
        assert_eq!(items[1].badge.as_deref(), Some("Paused"));
        assert_eq!(items[2].badge.as_deref(), Some("Restarting"));
        assert_eq!(items[3].badge.as_deref(), Some("Exited"));
        assert_eq!(
            items[0].subtitle,
            "nginx:1.27 · Up 3 hours · :8080→80, :8443→443"
        );
        assert_eq!(items[3].subtitle, "python:3.12 · Exited (1) 4 days ago");
        let preview = items[0].preview_text.as_deref().unwrap();
        assert!(preview.contains("**Container:** web"));
        assert!(preview.contains("**Short ID:** aaaaaaaaaaaa"));
        assert!(preview.contains("**Image:** nginx:1.27"));
        assert!(preview.contains("**State:** Running"));
        assert!(preview.contains("**Status:** Up 3 hours"));
        assert!(preview.contains("**Ports:** :8080→80, :8443→443"));
        assert!(preview.contains("docker exec -it web sh"));
        assert_eq!(mapped_port_summary(&rows[1].ports), ":5432→5432");
    }

    #[test]
    fn parses_image_listing_filters_none_and_builds_repo_or_id() {
        let listing = "\
sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\talpine\t3.19\t7.6MB\t2 weeks ago\n\
sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\t<none>\t<none>\t1.1MB\t3 days ago\n\
sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\tmyapp\t<none>\t142MB\t1 hour ago\n\
sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc\tghcr.io/acme/api\tv1.2.3\t88MB\t5 days ago\n";
        let rows = parse_image_listing(listing);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|row| row.repository != "<none>"));
        assert!(rows.iter().all(|row| !row.reference.contains("<none>")));
        assert_eq!(rows[0].reference, "alpine:3.19");
        assert_eq!(
            rows[1].reference,
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        );
        assert_eq!(
            image_reference(&rows[1].id, "myapp", "<none>"),
            Some(rows[1].reference.clone())
        );
        assert_eq!(rows[2].reference, "ghcr.io/acme/api:v1.2.3");
        assert!(image_reference("sha256:abc", "<none>", "<none>").is_none());

        let items = image_items(&rows, "alpine", "docker");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "alpine:3.19");
        assert_eq!(items[0].badge.as_deref(), Some("7.6MB"));
        let untagged = image_items(&rows, "myapp", "podman");
        assert_eq!(untagged[0].title, "myapp");
        assert_eq!(untagged[0].badge.as_deref(), Some("142MB"));
    }

    #[test]
    fn parses_docker_query_modes() {
        let empty = parse_docker_query("");
        assert_eq!(empty.view, DockerView::Containers);
        assert_eq!(empty.filter, "");

        let ps = parse_docker_query("ps redis");
        assert_eq!(ps.view, DockerView::Containers);
        assert_eq!(ps.filter, "redis");

        let img = parse_docker_query("img alpine");
        assert_eq!(img.view, DockerView::Images);
        assert_eq!(img.filter, "alpine");

        let images = parse_docker_query("images");
        assert_eq!(images.view, DockerView::Images);
        assert_eq!(images.filter, "");

        let nginx = parse_docker_query("nginx");
        assert_eq!(nginx.view, DockerView::Containers);
        assert_eq!(nginx.filter, "nginx");

        assert_eq!(
            parse_docker_query("image alpine:3").view,
            DockerView::Images
        );
        assert_eq!(parse_docker_query("  PS   redis  ").filter, "redis");
    }

    #[test]
    fn global_queries_are_exact() {
        for query in [
            "docker",
            "Docker",
            "  docker  ",
            "容器",
            "镜像",
            "docker ps",
            "Docker   PS",
            "docker img",
            "orbstack",
            "OrbStack",
            "podman",
        ] {
            assert!(matches_global_query(query), "{query}");
        }
        for query in [
            "",
            "dk",
            "dock",
            "dockerfile",
            "docker compose",
            "docker images",
            "docker ps redis",
            "pod",
            "podman ps",
            "容器管理",
            "镜像仓库",
            "orb",
            "nginx",
        ] {
            assert!(!matches_global_query(query), "{query}");
        }
        assert_eq!(global_docker_query("镜像").view, DockerView::Images);
        assert_eq!(global_docker_query("docker img").view, DockerView::Images);
        assert_eq!(
            global_docker_query("docker ps").view,
            DockerView::Containers
        );
        assert_eq!(META.id, "docker-manager");
        assert_eq!(META.name, "Docker");
        assert_eq!(META.trigger, "dk");
        assert_eq!(META.icon_key, "terminal");
        assert_eq!(META.accent_hex, "#0EA5E9");
        assert_eq!(META.category, "Developer");
        assert_eq!(META.debounce_ms, 120);
        assert!(META.placeholder.contains("img <name>"));
    }

    #[test]
    fn rejects_shell_metacharacters() {
        for bad in [
            "abc;id",
            "$(id)",
            "`id`",
            "ab'c",
            "ab\"c",
            "ab\nc",
            "ab\rc",
            "ab c",
            "",
            "alpine latest",
            "img|sh",
            "a&b",
            "a>b",
            "a<b",
            "name$(whoami)",
            "bad\u{2028}name",
        ] {
            assert!(!is_container_target(bad), "{bad:?}");
            assert!(!is_image_reference(bad), "{bad:?}");
            assert!(plan_action("stop", bad).is_err(), "{bad:?}");
            assert!(plan_action("run-image", bad).is_err(), "{bad:?}");
        }
        assert!(is_container_target("abc123def"));
        assert!(is_container_target("my.redis_1"));
        assert!(is_container_target("web-1"));
        assert!(!is_container_target("ghcr.io/acme/api:1"));
        assert!(is_image_reference("ghcr.io/acme/api:1.2"));
        assert!(is_image_reference("localhost:5000/app:tag"));
        assert!(is_image_reference("alpine@sha256:deadbeef"));
        assert!(!is_image_reference("alpine;rm"));
        assert!(plan_action("exec", "redis").is_ok());
        assert!(plan_action("rmi", "ghcr.io/acme/api:1.2").is_ok());
    }

    #[test]
    fn actions_match_running_stopped_and_image_contracts() {
        let rows = vec![
            container(
                "aaaaaaaaaaaa",
                "web",
                "nginx:1.27",
                "running",
                "Up 3 hours",
                "0.0.0.0:8080->80/tcp",
            ),
            container(
                "ffffdeadbeef",
                "batch",
                "python:3.12",
                "exited",
                "Exited (0) 1 day ago",
                "",
            ),
        ];
        let items = container_items(&rows, "", "docker");
        let running = &items[0];
        assert_eq!(execute_id(&running.primary_action), Some(("exec", "web")));
        assert_eq!(
            secondary_ids(running),
            ["stop", "restart", "logs", "rm-force"]
        );
        assert!(running.secondary_actions.iter().any(|action| {
            matches!(&action.action, ItemAction::CopyText { text } if text == "aaaaaaaaaaaa")
        }));
        let exec = plan_action("exec", "web").unwrap();
        assert!(exec.close_launcher);
        assert_eq!(exec.toast, "Opened shell in web");
        assert_eq!(exec.args, args(&["exec", "-it", "web", "sh"]));
        let stop = plan_action("stop", "web").unwrap();
        assert!(!stop.close_launcher);
        assert_eq!(stop.toast, "Stopped container web");
        assert_eq!(stop.args, args(&["stop", "web"]));
        assert_eq!(
            plan_action("restart", "web").unwrap().args,
            args(&["restart", "web"])
        );
        assert_eq!(
            plan_action("logs", "web").unwrap().args,
            args(&["logs", "-f", "web"])
        );
        assert_eq!(
            plan_action("rm-force", "web").unwrap().args,
            args(&["rm", "-f", "web"])
        );

        let stopped = &items[1];
        assert_eq!(
            execute_id(&stopped.primary_action),
            Some(("start", "batch"))
        );
        assert_eq!(secondary_ids(stopped), ["rm", "logs"]);
        assert!(
            !stopped
                .secondary_actions
                .iter()
                .any(|action| execute_id(&action.action).is_some_and(|(id, _)| id == "stop"))
        );
        let start = plan_action("start", "batch").unwrap();
        assert!(!start.close_launcher);
        assert_eq!(start.toast, "Started container batch");
        assert_eq!(
            plan_action("rm", "batch").unwrap().args,
            args(&["rm", "batch"])
        );

        let images = parse_image_listing(
            "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\talpine\t3.19\t142MB\t2 weeks ago\n",
        );
        let image = &image_items(&images, "", "docker")[0];
        assert_eq!(image.badge.as_deref(), Some("142MB"));
        assert_eq!(
            execute_id(&image.primary_action),
            Some(("run-image", "alpine:3.19"))
        );
        let run = plan_action("run-image", "alpine:3.19").unwrap();
        assert!(run.close_launcher);
        assert_eq!(run.args, args(&["run", "--rm", "-it", "alpine:3.19", "sh"]));
        assert!(image.secondary_actions.iter().any(|action| {
            matches!(&action.action, ItemAction::CopyText { text } if text == "alpine:3.19")
        }));
        assert!(image.secondary_actions.iter().any(|action| {
            matches!(&action.action, ItemAction::CopyText { text } if text == "docker run --rm -it alpine:3.19 sh")
        }));
        assert_eq!(secondary_ids(image), ["rmi"]);
        let remove = plan_action("rmi", "alpine:3.19").unwrap();
        assert!(!remove.close_launcher);
        assert_eq!(remove.args, args(&["rmi", "alpine:3.19"]));
        assert!(plan_action("pause", "web").is_err());
    }

    #[test]
    fn list_commands_are_tab_separated_argv() {
        let containers = container_list_command(Path::new("docker"));
        assert_eq!(containers.program, "docker");
        assert_eq!(
            containers.args,
            args(&["ps", "-a", "--no-trunc", "--format", CONTAINER_FORMAT])
        );
        assert!(CONTAINER_FORMAT.contains('\t'));
        assert!(CONTAINER_FORMAT.contains("{{.Ports}}"));
        assert!(!containers.args.iter().any(|arg| arg.contains("sh -c")));

        let images = image_list_command(Path::new("/opt/homebrew/bin/podman"));
        assert_eq!(images.program, "/opt/homebrew/bin/podman");
        assert_eq!(images.args, args(&["images", "--format", IMAGE_FORMAT]));
        assert!(IMAGE_FORMAT.contains('\t'));
        assert!(IMAGE_FORMAT.contains("{{.Repository}}"));
    }

    #[test]
    fn terminal_launch_quotes_argv_on_every_platform() {
        let cli = args(&["/usr/local/bin/docker", "exec", "-it", "redis", "sh"]);
        let terminal = macos_terminal_command(MacTerminal::TerminalApp, &cli).unwrap();
        assert_eq!(terminal.program, "osascript");
        assert_eq!(terminal.args[0], "-e");
        assert!(terminal.args[1].contains("do script"));
        assert!(terminal.args[1].contains("'/usr/local/bin/docker' 'exec' '-it' 'redis' 'sh'"));
        assert!(!terminal.args[1].contains("exec -it redis"));

        let iterm = macos_terminal_command(MacTerminal::ITerm2, &cli).unwrap();
        assert!(iterm.args[1].contains("iTerm2"));
        assert!(iterm.args[1].contains("'/usr/local/bin/docker'"));
        let ghostty = macos_terminal_command(MacTerminal::Ghostty, &cli).unwrap();
        assert!(ghostty.args[1].contains("Ghostty"));
        assert!(ghostty.args[1].contains("set command of cfg to"));

        assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
        assert!(shell_join(&args(&["docker", "exec\nid"])).is_err());
        let quoted = shell_join(&args(&["docker", "bad;rm", "$(id)", "`id`"])).unwrap();
        assert_eq!(quoted, "'docker' 'bad;rm' '$(id)' '`id`'");

        let gnome = linux_terminal_command("gnome-terminal", &cli);
        assert_eq!(gnome.program, "gnome-terminal");
        assert_eq!(gnome.args[0], "--");
        assert_eq!(gnome.args[1..], cli[..]);
        let xterm = linux_terminal_command("/usr/bin/xterm", &cli);
        assert_eq!(xterm.args[0], "-e");
        assert_eq!(xterm.args[1..], cli[..]);
        assert_eq!(
            pick_linux_terminal(Some("xterm;rm"), |_| true),
            "x-terminal-emulator"
        );
        assert_eq!(
            pick_linux_terminal(Some("/usr/bin/kitty"), |name| name == "/usr/bin/kitty"),
            "/usr/bin/kitty"
        );
        assert_eq!(
            pick_linux_terminal(None, |name| name == "konsole"),
            "konsole"
        );

        let wt = windows_terminal_command(true, &cli);
        assert_eq!(wt.program, "wt");
        assert_eq!(wt.args, cli);
        let cmd = windows_terminal_command(false, &cli);
        assert_eq!(cmd.program, "cmd");
        assert_eq!(cmd.args[0], "/C");
        assert_eq!(cmd.args[1], "start");
        assert_eq!(cmd.args[2], "");
        assert_eq!(cmd.args[3..], cli[..]);
    }

    #[test]
    fn literal_backslash_t_and_empty_listing_are_tolerated() {
        let listing = r"abc123\tworker\tbusybox\texited\tExited (0) 2 days ago\t";
        let rows = parse_container_listing(listing);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "worker");
        assert_eq!(rows[0].ports, "");
        let items = container_items(&rows, "missing", "docker");
        assert_eq!(items[0].id, "docker-manager:guide");
        let images = parse_image_listing("not-a-table\n");
        assert!(images.is_empty());
        assert_eq!(
            image_items(&images, "", "docker")[0].id,
            "docker-manager:guide"
        );
    }

    #[tokio::test]
    async fn execute_rejects_invalid_unknown_and_canceled_without_spawning() {
        let plugin = DockerManagerPlugin::new();
        let cancel = CancellationToken::new();
        let invalid = plugin
            .run_execute("exec", "redis;rm -rf /", &cancel)
            .await
            .expect_err("metacharacters");
        assert!(invalid.to_string().contains("invalid"), "{invalid:#}");
        let unknown = plugin
            .run_execute("pause", "redis", &cancel)
            .await
            .expect_err("unknown");
        assert!(unknown.to_string().contains("unsupported"), "{unknown:#}");
        let canceled = CancellationToken::new();
        canceled.cancel();
        let err = plugin
            .run_execute("stop", "redis", &canceled)
            .await
            .expect_err("canceled");
        assert!(err.to_string().contains("cancelled"), "{err:#}");
        let ctx = QueryContext {
            generation: 1,
            raw_query: "dk".to_owned(),
            trigger: Some("dk".to_owned()),
            terms: String::new(),
            limit: 20,
        };
        assert!(plugin.run_query(&ctx, &canceled).await.is_empty());
    }
}
