use crate::{ActionKind, ItemAction};

fn action(
    id: impl Into<String>,
    label: impl Into<String>,
    shortcut_hint: impl Into<String>,
    kind: ActionKind,
    target: impl Into<String>,
    icon_key: Option<String>,
    app_name: Option<String>,
) -> ItemAction {
    ItemAction {
        id: id.into(),
        label: label.into(),
        shortcut_hint: shortcut_hint.into(),
        icon_key,
        kind,
        target: target.into(),
        app_name,
    }
}

pub fn item_action(
    id: impl Into<String>,
    label: impl Into<String>,
    shortcut_hint: impl Into<String>,
    kind: ActionKind,
    target: impl Into<String>,
) -> ItemAction {
    action(id, label, shortcut_hint, kind, target, None, None)
}

pub fn action_copy(id: impl Into<String>, text: impl Into<String>) -> ItemAction {
    action(
        id,
        "Copy",
        "↩",
        ActionKind::CopyText,
        text,
        Some("copy".to_owned()),
        None,
    )
}

pub fn action_open_url(id: impl Into<String>, url: impl Into<String>) -> ItemAction {
    action(id, "Open", "↩", ActionKind::OpenUrl, url, None, None)
}

pub fn action_open_path(id: impl Into<String>, path: impl Into<String>) -> ItemAction {
    action(
        id,
        "Open",
        "↩",
        ActionKind::OpenPath,
        path,
        Some("folder".to_owned()),
        None,
    )
}

pub fn action_open_with_app(
    id: impl Into<String>,
    path: impl Into<String>,
    app_name: impl Into<String>,
) -> ItemAction {
    let app_name = app_name.into();
    action(
        id,
        format!("Open with {app_name}"),
        "↩",
        ActionKind::OpenWithApp,
        path,
        None,
        Some(app_name),
    )
}

pub fn action_reveal(id: impl Into<String>, path: impl Into<String>) -> ItemAction {
    action(
        id,
        "Reveal",
        "⌘R",
        ActionKind::RevealInFinder,
        path,
        Some("finder".to_owned()),
        None,
    )
}

pub fn action_paste(id: impl Into<String>, text: impl Into<String>) -> ItemAction {
    action(
        id,
        "Paste",
        "⌘V",
        ActionKind::PasteText,
        text,
        Some("paste".to_owned()),
        None,
    )
}

pub fn action_complete(id: impl Into<String>, query: impl Into<String>) -> ItemAction {
    action(
        id,
        "Complete",
        "Tab",
        ActionKind::CompleteQuery,
        query,
        None,
        None,
    )
}

pub fn action_exec(
    id: impl Into<String>,
    label: impl Into<String>,
    payload: impl Into<String>,
) -> ItemAction {
    action(
        id,
        label,
        "↩",
        ActionKind::PluginExecute,
        payload,
        None,
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructors_set_kind_target_and_app() {
        let copy = action_copy("copy", "hi");
        assert_eq!(copy.kind, ActionKind::CopyText);
        assert_eq!(copy.target, "hi");
        assert_eq!(copy.icon_key.as_deref(), Some("copy"));

        let open = action_open_url("open", "https://example.com");
        assert_eq!(open.kind, ActionKind::OpenUrl);
        assert_eq!(open.target, "https://example.com");

        let path = action_open_path("open-path", "/tmp/a");
        assert_eq!(path.kind, ActionKind::OpenPath);

        let with_app = action_open_with_app("open-app", "/tmp/a", "Safari");
        assert_eq!(with_app.kind, ActionKind::OpenWithApp);
        assert_eq!(with_app.app_name.as_deref(), Some("Safari"));
        assert_eq!(with_app.label, "Open with Safari");

        assert_eq!(
            action_reveal("reveal", "/tmp").kind,
            ActionKind::RevealInFinder
        );
        assert_eq!(action_paste("paste", "yo").kind, ActionKind::PasteText);
        assert_eq!(
            action_complete("complete", "gh rust").kind,
            ActionKind::CompleteQuery
        );
        let exec = action_exec("refresh", "Refresh", "now");
        assert_eq!(exec.kind, ActionKind::PluginExecute);
        assert_eq!(exec.id, "refresh");
        assert_eq!(exec.target, "now");

        let custom = item_action("copy-url", "Copy URL", "", ActionKind::CopyText, "x");
        assert!(custom.icon_key.is_none());
        assert!(custom.app_name.is_none());
        assert_eq!(custom.label, "Copy URL");
    }
}
