//! Guide rows when the engine is missing, empty, or failing.

use spark_plugin_guest::{ActionKind, ResultItem, item_action};

use crate::model::{DockerView, truncate_chars};
use crate::{ICON_KEY, PLUGIN_ID};

pub(crate) fn empty_view_item(view: DockerView, filter: &str) -> ResultItem {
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

pub(crate) fn daemon_guide(cli_name: &str, stderr: &str) -> ResultItem {
    let detail = stderr.trim();
    let lowered = detail.to_ascii_lowercase();
    let title = if lowered.contains("permission denied") {
        format!("{cli_name} socket permission denied — check Docker/Podman user permissions")
    } else if lowered.contains("cannot connect")
        || lowered.contains("daemon")
        || lowered.contains("not running")
        || lowered.contains("connection refused")
        || lowered.contains("podman machine")
    {
        format!("{cli_name} is not running — start Docker, OrbStack, or Podman")
    } else if detail.is_empty() {
        format!("{cli_name} failed — start the engine and try again")
    } else {
        format!("{cli_name} failed — check the engine and try again")
    };
    let subtitle = if detail.is_empty() {
        "Start Docker Desktop, OrbStack, Colima, or Podman, then press ⌘R to refresh.".to_owned()
    } else {
        truncate_chars(detail, 180)
    };
    guide_item(&title, &subtitle)
}

pub(crate) fn guide_item(title: &str, subtitle: &str) -> ResultItem {
    let subtitle = truncate_chars(subtitle.trim(), 180);
    ResultItem {
        id: format!("{PLUGIN_ID}:guide"),
        title: title.to_owned(),
        subtitle: subtitle.clone(),
        icon_key: ICON_KEY.to_owned(),
        badge: Some("Docker".to_owned()),
        path: None,
        preview_text: Some(format!("**{title}**\n\n{subtitle}")),
        autocomplete: None,
        score: 1,
        primary_action: item_action("copy-guide", "Copy", "", ActionKind::CopyText, title),
        secondary_actions: vec![item_action(
            "refresh",
            "Refresh List",
            "⌘R",
            ActionKind::PluginExecute,
            "refresh",
        )],
        control: None,
    }
}

pub(crate) fn missing_cli_item() -> ResultItem {
    guide_item(
        "Docker CLI not found — install Docker, OrbStack, or Podman",
        "Install Docker Desktop, OrbStack, Colima, Rancher Desktop, or Podman, then start the engine. Spark looks for `docker` on PATH and falls back to `podman`.",
    )
}

pub(crate) fn start_failed_item(cli_name: &str, detail: &str) -> ResultItem {
    guide_item(&format!("{cli_name} could not be started"), detail)
}
