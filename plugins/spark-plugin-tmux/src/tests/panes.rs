use spark_plugin_guest::{ActionKind, QueryInput};

use super::MockHost;
use crate::panes::{PANE_FORMAT, parse_panes, valid_target};
use crate::{execute_with, query_with};

const PANES: &str = "\
main\t1\teditor\t0\t/workspace/me/draki-spark\tnvim\t1\t1\t1
main\t1\teditor\t1\t/workspace/me/draki-spark/src\tzsh\t0\t1\t1
main\t2\tlogs\t0\t/var/log\ttail\t1\t0\t1
scratch\t0\tzsh\t0\t/tmp\tzsh\t1\t1\t0
broken\tx\n";

fn list_panes_cmd() -> String {
    format!("tmux list-panes -a -F {PANE_FORMAT}")
}

fn input(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: format!("tmux {terms}"),
        trigger: Some("tmux".to_owned()),
        terms: terms.to_owned(),
        limit: 20,
    }
}

#[test]
fn parses_panes_and_targets() {
    let panes = parse_panes(PANES);
    assert_eq!(panes.len(), 4);
    assert_eq!(panes[0].target(), "main:1.0");
    assert!(panes[0].is_current());
    assert!(!panes[1].is_current());
    assert!(
        !panes[3].is_current(),
        "detached sessions are never current"
    );
}

#[test]
fn lists_panes_with_the_current_pane_first_and_browse_actions() {
    let host = MockHost::default().with(&list_panes_cmd(), PANES);
    let items = query_with(&host, input("")).unwrap();
    assert_eq!(items.len(), 4);
    let first = &items[0];
    assert_eq!(first.id, "pane:main:1.0");
    assert_eq!(first.title, "main:1.0 · editor");
    assert_eq!(first.badge.as_deref(), Some("active"));
    assert_eq!(first.path.as_deref(), Some("/workspace/me/draki-spark"));
    assert_eq!(first.primary_action.kind, ActionKind::CompleteQuery);
    assert_eq!(first.primary_action.target, "/workspace/me/draki-spark/");
    let switch = &first.secondary_actions[0];
    assert_eq!(switch.kind, ActionKind::PluginExecute);
    assert_eq!(switch.target, "main:1.0");
}

#[test]
fn filters_by_terms() {
    let host = MockHost::default().with(&list_panes_cmd(), PANES);
    let items = query_with(&host, input("logs")).unwrap();
    assert_eq!(items[0].id, "pane:main:2.0");
    let none = query_with(&host, input("zzzzqqq")).unwrap();
    assert!(none.is_empty());
}

#[test]
fn no_server_yields_a_hint_and_other_errors_surface() {
    let host = MockHost::default().failing(
        &list_panes_cmd(),
        1,
        "no server running on /private/tmp/tmux-501/default",
    );
    let items = query_with(&host, input("")).unwrap();
    assert_eq!(items[0].id, "tmux:no-server");
    let host = MockHost::default();
    let err = query_with(&host, input("")).unwrap_err();
    assert!(err.contains("command not found"), "{err}");
}

#[test]
fn switch_action_runs_tmux_switch_client() {
    let host = MockHost::default().with("tmux switch-client -t main:2.0", "");
    let outcome = execute_with(&host, "switch", "main:2.0").unwrap();
    assert!(outcome.close_launcher);
    assert_eq!(outcome.toast.as_deref(), Some("Switched tmux to main:2.0"));
    assert!(execute_with(&host, "nope", "main:2.0").is_err());
    assert!(execute_with(&host, "switch", "-t evil").is_err());
}

#[test]
fn validates_targets() {
    assert_eq!(valid_target(" main:1.0 "), Ok("main:1.0"));
    assert!(valid_target("").is_err());
    assert!(valid_target("-L").is_err());
    assert!(valid_target("main").is_err());
    assert!(valid_target("main:1\n.0").is_err());
}
