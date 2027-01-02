use spark_plugin_guest::FrontmostApp;

use super::{MockHost, PS_TREE, ghostty, list_clients_cmd};
use crate::resolve_context_with;

const TREE: &str = "\
767 1 /Applications/Ghostty.app/Contents/MacOS/ghostty
938 767 /usr/bin/login
939 938 -/bin/zsh
10135 939 tmux
948 767 /usr/bin/login
949 948 -/bin/zsh
20135 949 tmux
10137 1 tmux
";

fn client(pid: u32, flags: &str, activity: u64, path: &str) -> String {
    format!("{pid}\t/dev/ttys0\t{flags}\t{activity}\t{path}\t1\t/dev/ttys9\tzsh\n")
}

#[test]
fn plain_shell_returns_none_after_one_ps_call() {
    let host = MockHost::default().with(PS_TREE, "767 1 ghostty\n938 767 login\n939 938 -zsh\n");
    assert!(
        resolve_context_with(&host, &ghostty(767))
            .unwrap()
            .is_none()
    );
    assert_eq!(
        host.commands(),
        vec![PS_TREE.to_owned()],
        "no tmux fork for plain shells"
    );
}

#[test]
fn focused_tab_pane_directory_wins() {
    let clients = client(10135, "attached,UTF-8", 900, "/workspace/me/older")
        + &client(
            20135,
            "attached,focused,UTF-8",
            100,
            "/workspace/me/focused",
        )
        + &client(
            55555,
            "attached,focused",
            999,
            "/workspace/me/another-terminal",
        );
    let host = MockHost::default()
        .with(PS_TREE, TREE)
        .with(&list_clients_cmd(&[]), &clients);
    let ctx = resolve_context_with(&host, &ghostty(767)).unwrap().unwrap();
    assert_eq!(ctx.active_dir.as_deref(), Some("/workspace/me/focused"));
    assert!(ctx.selected_files.is_empty());
}

#[test]
fn most_recent_activity_wins_without_focus_events() {
    let clients = client(10135, "attached", 900, "/workspace/me/recent")
        + &client(20135, "attached", 100, "/workspace/me/stale");
    let host = MockHost::default()
        .with(PS_TREE, TREE)
        .with(&list_clients_cmd(&[]), &clients);
    let ctx = resolve_context_with(&host, &ghostty(767)).unwrap().unwrap();
    assert_eq!(ctx.active_dir.as_deref(), Some("/workspace/me/recent"));
}

#[test]
fn custom_socket_clients_are_found_via_their_argv() {
    let host = MockHost::default()
        .with(PS_TREE, TREE)
        .with(
            &list_clients_cmd(&[]),
            &client(10135, "attached", 5, "/default"),
        )
        .with(
            "ps -o pid=,args= -p 20135",
            "20135 tmux -L work attach -t main\n",
        )
        .with(
            &list_clients_cmd(&["-L", "work"]),
            &client(20135, "attached", 50, "/workspace/me/work"),
        );
    let ctx = resolve_context_with(&host, &ghostty(767)).unwrap().unwrap();
    assert_eq!(ctx.active_dir.as_deref(), Some("/workspace/me/work"));
    let commands = host.commands();
    assert_eq!(commands.len(), 4, "{commands:?}");
}

#[test]
fn missing_tmux_binary_or_server_abstains() {
    let host = MockHost::default().with(PS_TREE, TREE).failing(
        &list_clients_cmd(&[]),
        1,
        "no server running on /tmp/tmux-501/default",
    );
    assert!(
        resolve_context_with(&host, &ghostty(767))
            .unwrap()
            .is_none()
    );

    let host = MockHost::default().with(PS_TREE, TREE);
    assert!(
        resolve_context_with(&host, &ghostty(767))
            .unwrap()
            .is_none()
    );
}

#[test]
fn relative_or_empty_pane_paths_abstain() {
    let host = MockHost::default()
        .with(PS_TREE, TREE)
        .with(&list_clients_cmd(&[]), &client(10135, "focused", 1, ""));
    assert!(
        resolve_context_with(&host, &ghostty(767))
            .unwrap()
            .is_none()
    );
}

#[test]
fn missing_pid_or_failed_ps_never_claims() {
    let no_pid = FrontmostApp {
        pid: None,
        bundle_id: Some("com.mitchellh.ghostty".into()),
        name: None,
    };
    let host = MockHost::default();
    assert!(resolve_context_with(&host, &no_pid).unwrap().is_none());
    assert!(host.commands().is_empty());
    assert!(resolve_context_with(&host, &ghostty(767)).is_err());
    let host = MockHost::default().failing(PS_TREE, 1, "ps: denied");
    let err = resolve_context_with(&host, &ghostty(767)).unwrap_err();
    assert!(err.contains("ps: denied"), "{err}");
}

#[test]
fn cancellation_stops_before_querying_tmux() {
    let mut host = MockHost::default().with(PS_TREE, TREE);
    host.canceled = true;
    assert!(
        resolve_context_with(&host, &ghostty(767))
            .unwrap()
            .is_none()
    );
    assert_eq!(host.commands(), vec![PS_TREE.to_owned()]);
}
