//! Result rows for containers, images, empty views, and daemon guides.

use spark_plugin_guest::{ActionKind, ItemAction, ResultItem, item_action};

use crate::guide::empty_view_item;
use crate::model::{
    ContainerRow, DockerView, EXITED_SCORE, IMAGE_SCORE, ImageRow, PAUSED_SCORE, RUNNING_SCORE,
    is_named, mapped_port_summary, short_id,
};
use crate::parse::{action_target, is_running, state_badge, state_rank};
use crate::{ICON_KEY, PLUGIN_ID};

use spark_plugin_guest::Scorer;

pub(crate) fn container_items(
    rows: &[ContainerRow],
    filter: &str,
    cli_name: &str,
) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(filter);
    let mut matched = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let short = short_id(&row.id);
        let ports = mapped_port_summary(&row.ports);
        if let Some(relevance) = scorer.score(&[
            row.name.as_str(),
            row.image.as_str(),
            row.id.as_str(),
            short.as_str(),
            row.status.as_str(),
            row.state.as_str(),
            ports.as_str(),
        ]) {
            matched.push((row, relevance, idx));
        }
    }
    matched.sort_by(|left, right| {
        state_rank(&left.0.state)
            .cmp(&state_rank(&right.0.state))
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| left.2.cmp(&right.2))
    });
    let mut seen = [0usize; 3];
    let mut items = Vec::with_capacity(matched.len());
    for (row, relevance, _) in matched {
        let rank = usize::from(state_rank(&row.state));
        let offset = seen[rank];
        seen[rank] += 1;
        let base = match rank {
            0 => RUNNING_SCORE,
            1 => PAUSED_SCORE,
            _ => EXITED_SCORE,
        };
        let bonus = relevance.clamp(0, 9_000) * 100;
        items.push(container_item(row, cli_name, base + bonus - offset as i64));
    }
    if items.is_empty() {
        items.push(empty_view_item(DockerView::Containers, filter));
    }
    items
}

pub(crate) fn image_items(rows: &[ImageRow], filter: &str, cli_name: &str) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(filter);
    let mut matched = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let short = short_id(&row.id);
        if let Some(relevance) = scorer.score(&[
            row.reference.as_str(),
            row.repository.as_str(),
            row.tag.as_str(),
            row.id.as_str(),
            short.as_str(),
        ]) {
            matched.push((row, relevance, idx));
        }
    }
    matched.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.2.cmp(&right.2)));
    let mut items = Vec::with_capacity(matched.len());
    for (offset, (row, relevance, _)) in matched.into_iter().enumerate() {
        let bonus = relevance.clamp(0, 9_000) * 100;
        let score = IMAGE_SCORE + bonus - offset as i64;
        items.push(image_item(row, cli_name, score));
    }
    if items.is_empty() {
        items.push(empty_view_item(DockerView::Images, filter));
    }
    items
}

pub(crate) fn limit_items(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    if limit > 0 {
        items.truncate(limit as usize);
    }
    items
}

fn container_item(row: &ContainerRow, cli_name: &str, score: i64) -> ResultItem {
    let target = action_target(row);
    let ports = mapped_port_summary(&row.ports);
    let running = is_running(&row.state);
    let primary_id = if running { "exec" } else { "start" };
    let primary = execute_action(
        primary_id,
        if running {
            "Open Shell"
        } else {
            "Start Container"
        },
        &target,
    );
    let mut secondary = if running {
        vec![
            named_execute("stop", "Stop Container", "⌘.", &target),
            named_execute("restart", "Restart Container", "⇧⌘R", &target),
            named_execute("logs", "Stream Logs in Terminal", "⌘L", &target),
            copy_action("copy-id", "Copy Container ID", "⌘C", &row.id),
            named_execute("rm-force", "Force Remove", "⌘⌫", &target),
        ]
    } else {
        vec![
            named_execute("rm", "Remove Container", "⌘⌫", &target),
            named_execute("logs", "Stream Logs in Terminal", "⌘L", &target),
            copy_action("copy-id", "Copy Container ID", "⌘C", &row.id),
        ]
    };
    secondary.push(named_execute("refresh", "Refresh List", "⌘R", "containers"));
    ResultItem {
        id: format!("{PLUGIN_ID}:container:{}", short_id(&row.id)),
        title: row.name.clone(),
        subtitle: container_subtitle(row, &ports),
        icon_key: ICON_KEY.to_owned(),
        badge: Some(state_badge(&row.state)),
        path: None,
        preview_text: Some(container_preview(row, cli_name, &target, &ports)),
        autocomplete: None,
        score,
        primary_action: primary,
        secondary_actions: secondary,
        control: None,
    }
}

fn image_item(row: &ImageRow, cli_name: &str, score: i64) -> ResultItem {
    let reference = row.reference.clone();
    let run_command = display_command(cli_name, &["run", "--rm", "-it", reference.as_str(), "sh"]);
    ResultItem {
        id: format!("{PLUGIN_ID}:image:{}", short_id(&row.id)),
        title: image_title(row),
        subtitle: image_subtitle(row),
        icon_key: ICON_KEY.to_owned(),
        badge: (!row.size.is_empty()).then(|| row.size.clone()),
        path: None,
        preview_text: Some(image_preview(row, &run_command)),
        autocomplete: None,
        score,
        primary_action: execute_action("run-image", "Run Image", &reference),
        secondary_actions: vec![
            copy_action("copy-image", "Copy Image Name", "⌘C", &reference),
            copy_action("copy-run", "Copy docker run Command", "⇧⌘C", &run_command),
            named_execute("rmi", "Remove Image", "⌘⌫", &reference),
            named_execute("refresh", "Refresh List", "⌘R", "images"),
        ],
        control: None,
    }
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

fn image_preview(row: &ImageRow, run_command: &str) -> String {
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

fn execute_action(action_id: &str, label: &str, target: &str) -> ItemAction {
    item_action(action_id, label, "↩", ActionKind::PluginExecute, target)
}

fn named_execute(action_id: &str, label: &str, shortcut: &str, target: &str) -> ItemAction {
    item_action(
        action_id,
        label,
        shortcut,
        ActionKind::PluginExecute,
        target,
    )
}

fn copy_action(id: &str, label: &str, shortcut: &str, text: &str) -> ItemAction {
    item_action(id, label, shortcut, ActionKind::CopyText, text)
}

fn display_command(cli_name: &str, args: &[&str]) -> String {
    let mut parts = Vec::with_capacity(args.len() + 1);
    parts.push(cli_name.to_owned());
    parts.extend(args.iter().map(|arg| (*arg).to_owned()));
    parts.join(" ")
}
