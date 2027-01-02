use super::support::{CONTAINERS, IMAGES, ScriptedHost, input};
use crate::cache::{CACHE_TTL_MS, cap_lines_utf8};
use crate::host_exec::validate_program_and_args;
use crate::model::{sanitize_display, truncate_chars};
use crate::terminal::{Launch, launch_for_host, spawn_launch};
use crate::{execute_with, query_with};

#[test]
fn kv_cache_serves_keystroke_filters_and_invalidates_on_refresh_and_mutation() {
    let mut host = ScriptedHost::docker();
    host.listing = Ok((0, CONTAINERS, ""));

    let all = query_with(&host, input(Some("dk"), "", "dk")).unwrap();
    assert_eq!(all[0].title, "web");
    let first_call_count = host.calls.borrow().len();
    assert_eq!(first_call_count, 2);

    // Subsequent keystrokes within TTL hit KV cache without spawning `docker`.
    host.now_ms.set(1_000 + CACHE_TTL_MS / 2);
    let filtered = query_with(&host, input(Some("dk"), "pg", "dk pg")).unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].title, "pg");
    assert_eq!(host.calls.borrow().len(), first_call_count);

    // Explicit `refresh` action invalidates cache and sets `refresh_results`.
    let refreshed = execute_with(&host, "refresh", "containers").unwrap();
    assert!(refreshed.refresh_results);
    assert!(!refreshed.close_launcher);

    let after_refresh = query_with(&host, input(Some("dk"), "web", "dk web")).unwrap();
    assert_eq!(after_refresh.len(), 1);
    assert_eq!(after_refresh[0].title, "web");
    assert!(host.calls.borrow().len() > first_call_count);

    // Mutating actions (`stop`) also invalidate the KV cache immediately.
    let calls_before_stop = host.calls.borrow().len();
    execute_with(&host, "stop", "web").unwrap();
    assert_eq!(
        host.kv
            .borrow()
            .get("cache:containers:v1")
            .map(String::as_str),
        Some("")
    );
    let calls_after_stop = host.calls.borrow().len();
    assert!(calls_after_stop > calls_before_stop);

    // Re-populate cache, confirm in-TTL hit, then verify TTL expiration triggers a fresh CLI fetch.
    query_with(&host, input(Some("dk"), "", "dk")).unwrap();
    let cached_calls = host.calls.borrow().len();
    query_with(&host, input(Some("dk"), "pg", "dk pg")).unwrap();
    assert_eq!(host.calls.borrow().len(), cached_calls);
    host.now_ms.set(host.now_ms.get() + CACHE_TTL_MS + 500);
    query_with(&host, input(Some("dk"), "web", "dk web")).unwrap();
    assert!(host.calls.borrow().len() > cached_calls);
}

#[test]
fn stopped_daemon_with_installed_binary_surfaces_daemon_guide_instead_of_missing_cli() {
    let mut host = ScriptedHost::docker();
    host.version_ok = &[];
    host.cli_installed = &["docker"];
    host.listing = Ok((
        1,
        "",
        "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?",
    ));
    let items = query_with(&host, input(Some("dk"), "", "dk")).unwrap();
    assert_eq!(items.len(), 1);
    assert!(
        items[0].title.contains("docker is not running"),
        "got {:?}",
        items[0].title
    );
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .any(|action| action.id == "refresh")
    );
}

#[test]
fn image_cache_isolated_from_containers_and_respects_limit() {
    let mut host = ScriptedHost::docker();
    host.listing = Ok((0, CONTAINERS, ""));
    let containers = query_with(&host, input(Some("dk"), "", "dk")).unwrap();
    assert_eq!(containers[0].title, "web");
    let after_containers = host.calls.borrow().len();

    host.listing = Ok((0, IMAGES, ""));
    let mut limited = input(Some("dk"), "img", "dk img");
    limited.limit = 2;
    let first = query_with(&host, limited).unwrap();
    assert_eq!(first.len(), 2);
    let after_images = host.calls.borrow().len();
    assert!(
        after_images > after_containers,
        "image view must not read container cache"
    );

    let second = query_with(&host, input(Some("dk"), "img alpine", "dk img alpine")).unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].title, "alpine:3.19");
    assert_eq!(host.calls.borrow().len(), after_images);

    // Container cache remains intact and unpolluted by image cache writes.
    let cached_pg = query_with(&host, input(Some("dk"), "pg", "dk pg")).unwrap();
    assert_eq!(cached_pg.len(), 1);
    assert_eq!(cached_pg[0].title, "pg");
    assert_eq!(host.calls.borrow().len(), after_images);
}

#[test]
fn utf8_cjk_and_emoji_truncation_and_line_capping_never_panic() {
    let cjk = "容器服务🚀生产环境状态异常请检查日志输出详情";
    assert_eq!(truncate_chars(cjk, 0), "");
    assert_eq!(truncate_chars(cjk, 6), "容器服务🚀…");
    assert_eq!(truncate_chars(cjk, cjk.chars().count()), cjk);
    for max in 0..=25 {
        let out = truncate_chars(cjk, max);
        assert!(out.chars().count() <= max);
    }
    let first_line = "111\t数据库🚀\tpostgres:16\trunning\t运行中 3 小时\t\n";
    let second_line = "222\t缓存服务\tredis:7\texited\t已退出\t\n";
    let listing = format!("{first_line}{second_line}");
    assert_eq!(cap_lines_utf8(&listing, first_line.len() + 5), first_line);
    assert_eq!(cap_lines_utf8(&listing, listing.len()), listing);
    for budget in 0..=listing.len() + 4 {
        let capped = cap_lines_utf8(&listing, budget);
        assert!(capped.len() <= budget);
    }
    assert_eq!(sanitize_display("web\n\t\x07🚀\u{2028}prod"), "web 🚀 prod");
}

#[test]
fn exec_and_spawn_validators_block_leading_dash_paths_and_control_chars() {
    let host = ScriptedHost::docker();
    assert!(validate_program_and_args("-docker", &[], false).is_err());
    assert!(validate_program_and_args("/usr/bin/docker", &[], false).is_err());
    assert!(validate_program_and_args("sh", &[], false).is_err());
    assert!(validate_program_and_args("docker", &["".to_owned()], false).is_err());
    assert!(validate_program_and_args("docker", &["ps\0".to_owned()], false).is_err());

    assert!(
        launch_for_host(
            &host,
            crate::model::HostOs::Linux,
            &["docker".to_owned(), "logs\x07".to_owned()]
        )
        .is_err()
    );
    assert!(
        spawn_launch(
            &host,
            &Launch {
                program: "-xterm".to_owned(),
                args: vec!["-e".to_owned(), "docker".to_owned()],
            }
        )
        .is_err()
    );
}
