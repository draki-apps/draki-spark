use super::support::*;

#[test]
fn include_cycle_stops_and_depth_is_four() {
    let fs = MemFs::new(&[
        (
            "/var/spark/.ssh/cycle-a",
            "Include cycle-a\nInclude cycle-b\nHost cycle-a\n    HostName 10.2.0.1\n",
        ),
        (
            "/var/spark/.ssh/cycle-b",
            "Include cycle-a\nHost cycle-b\n    HostName 10.2.0.2\n",
        ),
    ]);
    let cycled = parse_ssh_config(&fs, "/var/spark/.ssh/cycle-a", HOME);
    let mut aliases: Vec<&str> = cycled.iter().map(|item| item.alias.as_str()).collect();
    aliases.sort_unstable();
    assert_eq!(aliases, ["cycle-a", "cycle-b"]);

    let mut depth_files = Vec::new();
    for level in 0..=6 {
        let next = if level < 6 {
            format!("Include d{}\n", level + 1)
        } else {
            String::new()
        };
        depth_files.push((
            format!("{SSH}/d{level}"),
            format!("{next}Host level{level}\n    HostName 10.8.0.{level}\n"),
        ));
    }
    let depth_refs: Vec<(&str, &str)> = depth_files
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_str()))
        .collect();
    let nested = parse_ssh_config(&MemFs::new(&depth_refs), &format!("{SSH}/d0"), HOME);
    let nested_aliases: Vec<&str> = nested.iter().map(|item| item.alias.as_str()).collect();
    for level in 0..=MAX_INCLUDE_DEPTH {
        assert!(
            nested_aliases.contains(&format!("level{level}").as_str()),
            "{nested_aliases:?}"
        );
    }
    assert!(
        !nested_aliases
            .iter()
            .any(|alias| *alias == "level5" || *alias == "level6")
    );
}

#[test]
fn include_outside_ssh_dir_is_ignored() {
    let hosts = parse(&[
        (
            "/var/spark/.ssh/config",
            "\
Include ../outside.conf\n\
Include /tmp/evil.conf\n\
Include ~/secrets/extra\n\
Host kept\n\
    HostName 10.0.0.1\n\
",
        ),
        (
            "/var/spark/outside.conf",
            "Host escaped\n    HostName 10.9.9.1\n",
        ),
        ("/tmp/evil.conf", "Host evil\n    HostName 10.9.9.2\n"),
        (
            "/var/spark/secrets/extra",
            "Host secret\n    HostName 10.9.9.3\n",
        ),
    ]);
    assert_eq!(
        hosts
            .iter()
            .map(|item| item.alias.as_str())
            .collect::<Vec<_>>(),
        ["kept"]
    );
}

#[test]
fn host_star_and_wildcard_negation_patterns_inherit_with_first_match_wins() {
    let hosts = parse(&[
        (
            "/var/spark/.ssh/config",
            "\
Host *\n\
    User ubuntu\n\
    HostName 10.9.9.9\n\
Host prod-api\n\
    HostName 10.1.1.1\n\
Include conf.d/override.conf\n\
Host prod-bastion\n\
    HostName 10.1.1.254\n\
Host prod-* !prod-bastion\n\
    User deploy\n\
    ProxyJump prod-bastion\n\
Host app-*\n\
    HostName %h.corp.internal\n\
Host app-worker\n\
    Port 2202\n\
",
        ),
        (
            "/var/spark/.ssh/conf.d/override.conf",
            "\
Host prod-api\n\
    HostName 10.99.99.99\n\
    Port 2222\n\
",
        ),
    ]);
    // Concrete directive before `Include` wins over included override (OpenSSH first-match-wins),
    // while unset `Port 2222` from `Include` still merges in!
    let api = host(&hosts, "prod-api");
    assert_eq!(api.hostname, "10.1.1.1");
    assert_eq!(api.port, Some(2222));
    assert_eq!(api.user, "deploy");
    assert_eq!(api.proxy_jump, "prod-bastion");

    // `!prod-bastion` excludes `prod-bastion` from `Host prod-* !prod-bastion`, so it falls back to `Host *`.
    let bastion = host(&hosts, "prod-bastion");
    assert_eq!(bastion.user, "ubuntu");
    assert_eq!(bastion.proxy_jump, "");

    // `%h` in `HostName %h.corp.internal` expands to the concrete alias `app-worker`.
    let worker = host(&hosts, "app-worker");
    assert_eq!(worker.hostname, "app-worker.corp.internal");
    assert_eq!(worker.port, Some(2202));
    assert!(hosts.iter().all(|item| item.alias != "*"));
}

#[test]
fn windows_drive_ssh_config_and_glob_includes_resolve_without_leading_slash() {
    let win_fs = MemFs::new(&[
        (
            "C:\\work\\spark\\.ssh\\config",
            "\
Include conf.d\\*.conf\n\
Include ~\\.ssh\\extra.conf\n\
Include ..\\outside.conf\n\
Host win-box\n\
    HostName 192.168.1.10\n\
",
        ),
        (
            "C:\\work\\spark\\.ssh\\conf.d\\team.conf",
            "Host team-db\n    HostName 192.168.1.20\n",
        ),
        (
            "C:\\work\\spark\\.ssh\\extra.conf",
            "Host win-extra\n    HostName 192.168.1.30\n",
        ),
        (
            "C:\\work\\spark\\outside.conf",
            "Host escaped\n    HostName 192.168.1.99\n",
        ),
    ]);
    let hosts = parse_ssh_config(&win_fs, "C:\\work\\spark/.ssh/config", "C:\\work\\spark");
    let mut aliases: Vec<&str> = hosts.iter().map(|h| h.alias.as_str()).collect();
    aliases.sort_unstable();
    assert_eq!(aliases, ["team-db", "win-box", "win-extra"]);
}
