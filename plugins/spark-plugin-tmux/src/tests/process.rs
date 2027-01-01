use crate::process::{MAX_DEPTH, descendant_tmux_pids, is_tmux_client, parse_ps_tree};

/// Captured from a real Ghostty + tmux session on macOS, plus noise rows.
const MAC_TREE: &str = "    1     0 /sbin/launchd
  767     1 /Applications/Ghostty.app/Contents/MacOS/ghostty
  938   767 /usr/bin/login
  939   938 -/bin/zsh
10135   939 tmux
10137     1 tmux
10290 10137 -zsh
  500     1 /Applications/Google Chrome.app/Contents/MacOS/Google Chrome
  501   500 /Applications/Google Chrome.app/Contents/Frameworks/Google Chrome Helper
bogus line
";

#[test]
fn parses_rows_with_spaces_in_comm() {
    let rows = parse_ps_tree(MAC_TREE);
    assert_eq!(rows.len(), 9, "malformed rows are skipped");
    let chrome = rows.iter().find(|row| row.pid == 501).unwrap();
    assert_eq!(chrome.ppid, 500);
    assert!(chrome.name.ends_with("Google Chrome Helper"));
    let shell = rows.iter().find(|row| row.pid == 939).unwrap();
    assert_eq!(shell.name, "-/bin/zsh");
}

#[test]
fn finds_the_tmux_client_under_ghostty_login_and_shell() {
    let rows = parse_ps_tree(MAC_TREE);
    assert_eq!(descendant_tmux_pids(&rows, 767, MAX_DEPTH), vec![10135]);
    assert!(
        descendant_tmux_pids(&rows, 767, 2).is_empty(),
        "depth 3 is required for ghostty -> login -> zsh -> tmux"
    );
    assert!(
        !descendant_tmux_pids(&rows, 767, MAX_DEPTH).contains(&10137),
        "the daemonized server is reparented to launchd, outside the terminal subtree"
    );
}

#[test]
fn plain_shells_have_no_tmux_descendants() {
    let tree = "767 1 ghostty\n938 767 login\n939 938 -zsh\n940 939 vim\n";
    assert!(descendant_tmux_pids(&parse_ps_tree(tree), 767, MAX_DEPTH).is_empty());
}

#[test]
fn depth_limit_and_multiple_tabs() {
    let tree = "\
10 1 ghostty
11 10 login
12 11 zsh
13 12 tmux
21 10 login
22 21 zsh
23 22 tmux
31 10 login
32 31 zsh
33 32 sudo
34 33 bash
35 34 tmux
";
    let rows = parse_ps_tree(tree);
    assert_eq!(descendant_tmux_pids(&rows, 10, MAX_DEPTH), vec![13, 23]);
    assert_eq!(descendant_tmux_pids(&rows, 10, 5), vec![13, 23, 35]);
    assert!(descendant_tmux_pids(&rows, 999, MAX_DEPTH).is_empty());
}

#[test]
fn cycles_and_self_parents_terminate() {
    let tree = "5 5 tmux\n6 7 zsh\n7 6 tmux\n";
    let rows = parse_ps_tree(tree);
    assert!(descendant_tmux_pids(&rows, 5, MAX_DEPTH).is_empty());
    assert_eq!(descendant_tmux_pids(&rows, 6, MAX_DEPTH), vec![7]);
}

#[test]
fn recognizes_tmux_client_names_across_platforms() {
    for name in ["tmux", "/opt/homebrew/bin/tmux", "-tmux", "tmux: client"] {
        assert!(is_tmux_client(name), "{name}");
    }
    for name in ["tmux: server", "tmuxinator", "zsh", "xtmux", ""] {
        assert!(!is_tmux_client(name), "{name}");
    }
}
