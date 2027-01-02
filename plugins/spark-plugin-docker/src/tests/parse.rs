use spark_plugin_guest::{ActionKind, SparkGuestPlugin};

use super::support::{CONTAINERS, IMAGES, args, container};
use crate::DockerPlugin;
use crate::host_exec::{container_list_args, image_list_args};
use crate::items::{container_items, image_items};
use crate::model::{
    CONTAINER_FORMAT, DockerView, IMAGE_FORMAT, MacTerminal, global_docker_query,
    is_container_target, is_image_reference, mapped_port_summary, matches_global_query,
    parse_docker_query, plan_action, query_from_context,
};
use crate::parse::{parse_container_listing, parse_image_listing};
use crate::terminal::{
    applescript_string, linux_terminal_command, macos_terminal_command, shell_join,
    shell_single_quote, windows_terminal_command,
};

#[test]
fn parses_container_listing_ports_and_sorts_running_first() {
    let rows = parse_container_listing(CONTAINERS);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[2].name, "web");
    assert_eq!(mapped_port_summary(&rows[2].ports), ":8080→80, :8443→443");
    assert_eq!(mapped_port_summary(&rows[0].ports), "");
    assert_eq!(mapped_port_summary("80/tcp"), "");

    let items = container_items(&rows, "", "docker");
    assert_eq!(
        items
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>(),
        ["web", "pg", "retry", "batch"]
    );
    assert!(items[0].score > items[1].score);
    assert!(items[2].score > items[3].score);
    assert_eq!(items[0].badge.as_deref(), Some("Running"));
    assert_eq!(items[1].badge.as_deref(), Some("Paused"));
    assert_eq!(items[2].badge.as_deref(), Some("Restarting"));
    assert_eq!(items[3].badge.as_deref(), Some("Exited"));
    assert_eq!(
        items[0].subtitle,
        "nginx:1.27 · Up 3 hours · :8080→80, :8443→443"
    );
    assert_eq!(items[3].subtitle, "python:3.12 · Exited (1) 4 days ago");
    let preview = items[0].preview_text.as_deref().unwrap();
    assert!(preview.contains("**Container:** web"));
    assert!(preview.contains("**Short ID:** aaaaaaaaaaaa"));
    assert!(preview.contains("**Image:** nginx:1.27"));
    assert!(preview.contains("**State:** Running"));
    assert!(preview.contains("**Status:** Up 3 hours"));
    assert!(preview.contains("**Ports:** :8080→80, :8443→443"));
    assert!(preview.contains("docker exec -it web sh"));
    assert_eq!(mapped_port_summary(&rows[1].ports), ":5432→5432");
    assert_eq!(items[0].primary_action.id, "exec");
    assert_eq!(items[0].primary_action.target, "web");
    assert_eq!(
        items[0]
            .secondary_actions
            .iter()
            .filter(|action| action.kind == ActionKind::PluginExecute)
            .map(|action| action.id.as_str())
            .collect::<Vec<_>>(),
        ["stop", "restart", "logs", "rm-force", "refresh"]
    );
    assert_eq!(items[3].primary_action.id, "start");
    assert_eq!(items[3].primary_action.target, "batch");
}

#[test]
fn parses_image_listing_filters_none_and_builds_repo_or_id() {
    let rows = parse_image_listing(IMAGES);
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.repository != "<none>"));
    assert!(rows.iter().all(|row| !row.reference.contains("<none>")));
    assert_eq!(rows[0].reference, "alpine:3.19");
    assert_eq!(rows[2].reference, "ghcr.io/acme/api:v1.2.3");
    let items = image_items(&rows, "alpine", "docker");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "alpine:3.19");
    assert_eq!(items[0].badge.as_deref(), Some("7.6MB"));
    assert_eq!(items[0].primary_action.id, "run-image");
    assert_eq!(items[0].primary_action.target, "alpine:3.19");
    assert!(items[0].secondary_actions.iter().any(|action| {
        action.kind == ActionKind::CopyText && action.target == "docker run --rm -it alpine:3.19 sh"
    }));
    let untagged = image_items(&rows, "myapp", "podman");
    assert_eq!(untagged[0].title, "myapp");
}

#[test]
fn parses_docker_query_modes_and_global_queries() {
    assert_eq!(parse_docker_query("").view, DockerView::Containers);
    assert_eq!(parse_docker_query("ps redis").filter, "redis");
    assert_eq!(parse_docker_query("img alpine").view, DockerView::Images);
    assert_eq!(parse_docker_query("images").view, DockerView::Images);
    assert_eq!(parse_docker_query("nginx").filter, "nginx");
    assert_eq!(
        parse_docker_query("image alpine:3").view,
        DockerView::Images
    );
    assert_eq!(parse_docker_query("  PS   redis  ").filter, "redis");
    for query in [
        "docker",
        "Docker",
        "  docker  ",
        "容器",
        "镜像",
        "docker ps",
        "Docker   PS",
        "docker img",
        "orbstack",
        "OrbStack",
        "podman",
    ] {
        assert!(matches_global_query(query), "{query}");
    }
    for query in [
        "",
        "dk",
        "dockerfile",
        "docker compose",
        "容器管理",
        "nginx",
    ] {
        assert!(!matches_global_query(query), "{query}");
    }
    assert_eq!(global_docker_query("镜像").view, DockerView::Images);
    assert_eq!(global_docker_query("docker img").view, DockerView::Images);
    assert_eq!(
        global_docker_query("docker ps").view,
        DockerView::Containers
    );
    let global = query_from_context(None, "", "镜像");
    assert_eq!(global.view, DockerView::Images);
    assert!(global.filter.is_empty());
    let triggered = query_from_context(Some("dk"), "img alpine", "dk img alpine");
    assert_eq!(triggered.view, DockerView::Images);
    assert_eq!(triggered.filter, "alpine");
    let info = DockerPlugin::info();
    let manifest = include_str!("../../spark-plugin.toml");
    assert_eq!(info.id, "docker-manager");
    assert_eq!(info.name, "Docker");
    assert_eq!(info.default_trigger, "dk");
    assert_eq!(info.icon_key, "terminal");
    assert_eq!(info.accent_hex, "#0EA5E9");
    assert_eq!(
        info.description,
        "Manage containers, images, shell exec, and quick runs"
    );
    assert!(info.placeholder.contains("img <name>"));
    assert!(manifest.contains(&format!("id = \"{}\"", info.id)));
    assert!(manifest.contains(&format!("trigger = \"{}\"", info.default_trigger)));
}

#[test]
fn rejects_shell_metacharacters_and_leading_dashes() {
    for bad in [
        "abc;id",
        "$(id)",
        "`id`",
        "ab'c",
        "ab\"c",
        "ab\nc",
        "ab c",
        "",
        "alpine latest",
        "img|sh",
        "a&b",
        "-it",
        "--rm",
        "bad\u{2028}name",
    ] {
        assert!(!is_container_target(bad), "{bad:?}");
        assert!(!is_image_reference(bad), "{bad:?}");
        assert!(plan_action("stop", bad).is_err(), "{bad:?}");
        assert!(plan_action("run-image", bad).is_err(), "{bad:?}");
    }
    assert!(is_container_target("abc123def"));
    assert!(is_container_target("my.redis_1"));
    assert!(is_container_target("web-1"));
    assert!(!is_container_target("ghcr.io/acme/api:1"));
    assert!(is_image_reference("ghcr.io/acme/api:1.2"));
    assert!(is_image_reference("localhost:5000/app:tag"));
    assert!(is_image_reference("alpine@sha256:deadbeef"));
    assert!(plan_action("exec", "redis").is_ok());
    assert!(plan_action("rmi", "ghcr.io/acme/api:1.2").is_ok());
}

#[test]
fn actions_match_running_stopped_and_image_contracts() {
    let rows = vec![
        container(
            "aaaaaaaaaaaa",
            "web",
            "nginx:1.27",
            "running",
            "Up 3 hours",
            "0.0.0.0:8080->80/tcp",
        ),
        container(
            "ffffdeadbeef",
            "batch",
            "python:3.12",
            "exited",
            "Exited (0) 1 day ago",
            "",
        ),
    ];
    let items = container_items(&rows, "", "docker");
    assert_eq!(items[0].primary_action.id, "exec");
    let exec = plan_action("exec", "web").unwrap();
    assert!(exec.close_launcher);
    assert_eq!(exec.toast, "Opened shell in web");
    assert_eq!(exec.args, args(&["exec", "-it", "web", "sh"]));
    let stop = plan_action("stop", "web").unwrap();
    assert!(!stop.close_launcher);
    assert_eq!(stop.args, args(&["stop", "web"]));
    assert_eq!(
        plan_action("restart", "web").unwrap().args,
        args(&["restart", "web"])
    );
    assert_eq!(
        plan_action("logs", "web").unwrap().args,
        args(&["logs", "-f", "web"])
    );
    assert_eq!(
        plan_action("rm-force", "web").unwrap().args,
        args(&["rm", "-f", "web"])
    );
    assert_eq!(items[1].primary_action.id, "start");
    let start = plan_action("start", "batch").unwrap();
    assert!(!start.close_launcher);
    assert_eq!(start.toast, "Started container batch");
    assert_eq!(
        plan_action("rm", "batch").unwrap().args,
        args(&["rm", "batch"])
    );

    let images = parse_image_listing(
        "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\talpine\t3.19\t142MB\t2 weeks ago\n",
    );
    let image = &image_items(&images, "", "docker")[0];
    let run = plan_action("run-image", "alpine:3.19").unwrap();
    assert!(run.close_launcher);
    assert_eq!(run.args, args(&["run", "--rm", "-it", "alpine:3.19", "sh"]));
    assert!(run.args.windows(2).any(|pair| pair == ["--rm", "-it"]));
    assert!(run.args.iter().any(|arg| arg == "sh"));
    assert_eq!(image.primary_action.target, "alpine:3.19");
    let remove = plan_action("rmi", "alpine:3.19").unwrap();
    assert!(!remove.close_launcher);
    assert_eq!(remove.args, args(&["rmi", "alpine:3.19"]));
    assert!(plan_action("pause", "web").is_err());
    for arg in &run.args {
        assert!(
            !arg.chars()
                .any(|ch| matches!(ch, ';' | '|' | '&' | '$' | '`' | ' ' | '\n'))
        );
    }
}

#[test]
fn list_commands_are_tab_separated_argv() {
    let containers = container_list_args();
    assert_eq!(
        containers,
        args(&["ps", "-a", "--no-trunc", "--format", CONTAINER_FORMAT])
    );
    assert!(CONTAINER_FORMAT.contains('\t'));
    assert!(CONTAINER_FORMAT.contains("{{.Ports}}"));
    assert!(!containers.iter().any(|arg| arg.contains("sh -c")));
    let images = image_list_args();
    assert_eq!(images, args(&["images", "--format", IMAGE_FORMAT]));
    assert!(IMAGE_FORMAT.contains("{{.Repository}}"));
}

#[test]
fn terminal_launch_quotes_argv_without_shell_interpolation() {
    let cli = args(&["docker", "exec", "-it", "redis", "sh"]);
    let terminal = macos_terminal_command(MacTerminal::TerminalApp, &cli).unwrap();
    assert_eq!(terminal.program, "osascript");
    assert_eq!(terminal.args[0], "-e");
    assert!(terminal.args[1].contains("do script"));
    assert!(terminal.args[1].contains("'docker' 'exec' '-it' 'redis' 'sh'"));
    assert!(!terminal.args[1].contains("exec -it redis"));
    assert_eq!(shell_single_quote("a'b"), "'a'\\''b'");
    assert!(shell_join(&args(&["docker", "exec\nid"])).is_err());
    let quoted = shell_join(&args(&["docker", "bad;rm", "$(id)", "`id`"])).unwrap();
    assert_eq!(quoted, "'docker' 'bad;rm' '$(id)' '`id`'");
    assert!(applescript_string("a\"b").contains("\\\""));

    let gnome = linux_terminal_command("gnome-terminal", &cli);
    assert_eq!(gnome.program, "gnome-terminal");
    assert_eq!(gnome.args[0], "--");
    assert_eq!(gnome.args[1..], cli[..]);
    let xterm = linux_terminal_command("xterm", &cli);
    assert_eq!(xterm.args[0], "-e");
    assert_eq!(xterm.args[1..], cli[..]);
    let wt = windows_terminal_command(true, &cli);
    assert_eq!(wt.program, "wt");
    assert_eq!(wt.args[..4], args(&["-w", "0", "new-tab", "--"]));
    assert_eq!(wt.args[4..], cli[..]);
    let cmd = windows_terminal_command(false, &cli);
    assert_eq!(cmd.program, "cmd");
    assert_eq!(cmd.args[..3], args(&["/C", "start", ""]));
    assert_eq!(cmd.args[3..], cli[..]);
}

#[test]
fn literal_backslash_t_and_empty_listing_are_tolerated() {
    let listing = r"abc123\tworker\tbusybox\texited\tExited (0) 2 days ago\t";
    let rows = parse_container_listing(listing);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "worker");
    assert_eq!(rows[0].ports, "");
    let items = container_items(&rows, "missing", "docker");
    assert_eq!(items[0].id, "docker-manager:guide");
    assert!(parse_image_listing("not-a-table\n").is_empty());
    assert_eq!(image_items(&[], "", "docker")[0].id, "docker-manager:guide");
}
