use std::path::PathBuf;

use super::super::ContextProviderRegistry;
use super::super::support::app_ref;
use super::{
    Descendant, accept_directory, choose_descendant, is_interactive_shell, parse_lsof_cwd,
    parse_pgrep_children, parse_proc_children_file, parse_ps_tty, proc_comm_name,
};

#[test]
fn parses_lsof_fn_cwd_record() {
    let path = parse_lsof_cwd("p123\nfcwd\nn/Users/foo/bar\n").expect("cwd");
    assert_eq!(path, PathBuf::from("/Users/foo/bar"));
    assert!(parse_lsof_cwd("p123\nftxt\nn/usr/bin/zsh\n").is_none());
    assert!(parse_lsof_cwd("p9\nn/Users/foo/bar\nfcwd\n").is_none());
    assert!(parse_lsof_cwd("").is_none());
}

#[test]
fn prefers_deep_shells_and_foreground_tty_processes() {
    let descendants = vec![
        Descendant {
            pid: 10,
            depth: 1,
            name: "zsh".to_string(),
        },
        Descendant {
            pid: 50,
            depth: 3,
            name: "node".to_string(),
        },
        Descendant {
            pid: 12,
            depth: 2,
            name: "-fish".to_string(),
        },
    ];
    let chosen = choose_descendant(&descendants).unwrap();
    assert_eq!(chosen.pid, 12);

    let plain = vec![
        Descendant {
            pid: 4,
            depth: 3,
            name: "ruby".to_string(),
        },
        Descendant {
            pid: 9,
            depth: 2,
            name: "node".to_string(),
        },
    ];
    assert_eq!(choose_descendant(&plain).unwrap().pid, 4);
    assert!(is_interactive_shell("/bin/bash"));
    assert!(is_interactive_shell("nu"));
    assert!(!is_interactive_shell("ssh"));

    let tty = parse_ps_tty("  10 S    node\n  22 S+   zsh\n  21 S+   less\n").unwrap();
    assert_eq!(tty, (22, "zsh".to_string()));
    assert_eq!(
        parse_pgrep_children("15 zsh\n16 /bin/bash\n"),
        vec![(15, "zsh".to_string()), (16, "/bin/bash".to_string())]
    );
}

#[test]
fn linux_terminals_match_and_proc_children_parse() {
    let registry = ContextProviderRegistry::with_defaults();
    for bundle in [
        "org.gnome.Terminal",
        "org.kde.konsole",
        "org.wezfurlong.wezterm",
        "io.alacritty.Alacritty",
    ] {
        assert_eq!(
            registry.matching_provider_id(&app_ref(Some(bundle), None)),
            Some("terminal"),
            "{bundle}"
        );
    }
    for name in [
        "GNOME Terminal",
        "gnome-terminal",
        "Konsole",
        "konsole",
        "wezterm",
        "ghostty",
        "alacritty",
    ] {
        assert_eq!(
            registry.matching_provider_id(&app_ref(None, Some(name))),
            Some("terminal"),
            "{name}"
        );
    }
    assert_eq!(
        parse_proc_children_file("  15 16\n42\n0\n"),
        vec![15, 16, 42]
    );
    assert!(parse_proc_children_file("").is_empty());
    assert_eq!(proc_comm_name(" zsh\n").as_deref(), Some("zsh"));
    assert!(proc_comm_name(" \n").is_none());
}

#[test]
fn root_cwd_is_kept_only_for_a_real_shell() {
    assert!(accept_directory(PathBuf::from("/"), true).is_some());
    assert!(accept_directory(PathBuf::from("/"), false).is_none());
    assert!(accept_directory(PathBuf::from(""), true).is_none());
    let missing = PathBuf::from("/this/spark/context/directory/does/not/exist");
    assert!(accept_directory(missing, true).is_none());
}
