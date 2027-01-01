use super::support::*;
use crate::{execute_with, query_with};

#[test]
fn alias_safety_and_glob_include() {
    assert!(is_valid_alias("web-1.internal"));
    assert!(!is_valid_alias("-bad"));
    assert!(!is_valid_alias("host name"));
    assert!(component_matches("*.conf", "a.conf"));
    assert!(!component_matches("*.conf", ".hidden.conf"));
    assert!(glob_match("a?c", "abc"));

    let hosts = parse(&[
        (
            "/home/spark/.ssh/config",
            "\
Host *\n\
    User ubuntu\n\
Include conf.d/*.conf\n\
Host -bad \"host name\" web-1.internal\n\
    HostName 10.4.4.4\n\
",
        ),
        (
            "/home/spark/.ssh/conf.d/a.conf",
            "Host from-glob\n    HostName 10.5.5.5\n",
        ),
        (
            "/home/spark/.ssh/conf.d/.hidden.conf",
            "Host hidden\n    HostName 10.6.6.6\n",
        ),
        (
            "/home/spark/.ssh/conf.d/notes.txt",
            "Host txt\n    HostName 10.7.7.7\n",
        ),
    ]);
    let mut aliases: Vec<&str> = hosts.iter().map(|item| item.alias.as_str()).collect();
    aliases.sort_unstable();
    assert_eq!(
        aliases,
        ["-bad", "from-glob", "host name", "web-1.internal"]
    );
    assert_eq!(host(&hosts, "from-glob").user, "ubuntu");
    assert_eq!(host(&hosts, "web-1.internal").hostname, "10.4.4.4");
    let items = items_from_hosts(&hosts, "");
    let titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["from-glob", "web-1.internal"]);
}

#[test]
fn connect_argv_and_applescript_keep_alias_escaped() {
    let mac = connect_command("web-1.internal", "macos", "");
    assert_eq!(mac.program, "osascript");
    assert!(mac.args[1].contains("ssh web-1.internal"));
    assert_eq!(
        mac.args
            .iter()
            .filter(|arg| arg.contains("web-1.internal"))
            .count(),
        1
    );
    assert!(!mac.args.iter().any(|arg| arg.contains("sh -c")));

    let ghost = connect_command("web-1.internal", "macos", "Ghostty");
    assert_eq!(ghost.program, "open");
    assert!(ghost.args.iter().any(|arg| arg == "web-1.internal"));
    assert_eq!(
        ghost
            .args
            .iter()
            .filter(|arg| *arg == "web-1.internal")
            .count(),
        1
    );

    let linux = connect_command("web-1.internal", "linux", "gnome-terminal");
    assert_eq!(linux.program, "gnome-terminal");
    assert_eq!(linux.args, ["--", "ssh", "web-1.internal"]);

    let quoted = applescript_string("ssh web-1.internal");
    assert_eq!(quoted, "ssh web-1.internal");
    assert_eq!(applescript_string("a\"b\\c"), "a\\\"b\\\\c");
}

#[test]
fn query_returns_guide_copy_actions_and_connect() {
    let empty = MemFs::new(&[]);
    let guide = query_with(
        &empty,
        QueryInput {
            raw_query: "ssh".to_owned(),
            trigger: Some("ssh".to_owned()),
            terms: String::new(),
            limit: 0,
        },
    )
    .expect("guide");
    assert_eq!(guide.len(), 1);
    assert_eq!(guide[0].title, MISSING_HOSTS_TITLE);

    let fs = MemFs::new(&[(
        "/home/spark/.ssh/config",
        "\
Host *\n\
    User ubuntu\n\
Host web-1.internal\n\
    HostName 10.1.1.1\n\
    Port 2222\n\
    ProxyJump bastion\n\
",
    )]);
    let items = query_with(
        &fs,
        QueryInput {
            raw_query: "ssh web".to_owned(),
            trigger: Some("ssh".to_owned()),
            terms: "web".to_owned(),
            limit: 0,
        },
    )
    .expect("items");
    assert_eq!(items.len(), 1);
    let item = &items[0];
    assert_eq!(item.title, "web-1.internal");
    assert_eq!(item.subtitle, "ubuntu@10.1.1.1:2222 via bastion");
    assert_eq!(item.primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(item.primary_action.id, "connect");
    assert_eq!(item.primary_action.target, "web-1.internal");
    assert_eq!(item.secondary_actions[0].label, "Copy ssh Command");
    assert_eq!(item.secondary_actions[0].target, "ssh web-1.internal");
    assert_eq!(item.secondary_actions[0].kind, ActionKind::CopyText);
    assert_eq!(item.secondary_actions[1].label, "Copy HostName");
    assert_eq!(item.secondary_actions[1].target, "10.1.1.1");
    assert_eq!(item.secondary_actions[2].label, "Copy scp Template");
    assert_eq!(
        item.secondary_actions[2].target,
        "scp ./file web-1.internal:~/"
    );

    let err = execute_with(&fs, "connect", "-bad").expect_err("reject");
    assert!(err.contains("invalid"));
    let outcome = execute_with(&fs, "connect", "web-1.internal").expect("connect");
    assert!(outcome.close_launcher);
    assert!(!outcome.refresh_results);
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Connecting to web-1.internal…")
    );
    assert!(matches_global_query("  SSH  "));
    assert!(matches_global_query("连接服务器"));
    assert!(!matches_global_query("ssh prod"));
}
