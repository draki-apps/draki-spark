use super::support::*;

#[test]
fn include_cycle_stops_and_depth_is_four() {
    let fs = MemFs::new(&[
        (
            "/home/spark/.ssh/cycle-a",
            "Include cycle-a\nInclude cycle-b\nHost cycle-a\n    HostName 10.2.0.1\n",
        ),
        (
            "/home/spark/.ssh/cycle-b",
            "Include cycle-a\nHost cycle-b\n    HostName 10.2.0.2\n",
        ),
    ]);
    let cycled = parse_ssh_config(&fs, "/home/spark/.ssh/cycle-a", HOME);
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
            "/home/spark/.ssh/config",
            "\
Include ../outside.conf\n\
Include /tmp/evil.conf\n\
Include ~/secrets/extra\n\
Host kept\n\
    HostName 10.0.0.1\n\
",
        ),
        (
            "/home/spark/outside.conf",
            "Host escaped\n    HostName 10.9.9.1\n",
        ),
        ("/tmp/evil.conf", "Host evil\n    HostName 10.9.9.2\n"),
        (
            "/home/spark/secrets/extra",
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
fn host_star_is_inheritance_not_an_alias() {
    let hosts = parse(&[(
        "/home/spark/.ssh/config",
        "\
Host *\n\
    User ubuntu\n\
    HostName 10.9.9.9\n\
Host web-1.internal\n\
    HostName 10.1.1.1\n\
",
    )]);
    assert_eq!(hosts.len(), 1);
    assert_eq!(host(&hosts, "web-1.internal").user, "ubuntu");
    assert_eq!(host(&hosts, "web-1.internal").hostname, "10.1.1.1");
    assert!(hosts.iter().all(|item| item.alias != "*"));
}
