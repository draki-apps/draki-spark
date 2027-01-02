use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

#[cfg(unix)]
use super::exec::MAX_CAPTURE_BYTES;
use super::exec::{ExecError, run_argv_bounded, run_fallbacks_sync, validate_argv};
use super::platform::{SystemExecPlan, format_actionable_error, linux_plan};
use super::search_system_commands;

#[test]
fn argv_validator_rejects_shells_empty_programs_and_nul_bytes() {
    for shell in [
        "sh",
        "/bin/sh",
        "bash",
        "/bin/bash",
        "zsh",
        "dash",
        "cmd",
        "cmd.exe",
        r"C:\Windows\System32\cmd.exe",
    ] {
        let err = validate_argv(&[shell, "-c", "echo hi"]).unwrap_err();
        assert!(
            matches!(err, ExecError::InvalidArgv(_)),
            "must reject shell `{shell}`: {err}"
        );
    }
    assert!(matches!(validate_argv(&[]), Err(ExecError::InvalidArgv(_))));
    assert!(matches!(
        validate_argv(&["   "]),
        Err(ExecError::InvalidArgv(_))
    ));
    assert!(matches!(
        validate_argv(&["pmset", "sleep\0now"]),
        Err(ExecError::InvalidArgv(_))
    ));
    assert!(validate_argv(&["pmset", "sleepnow"]).is_ok());
}

#[test]
fn unavailable_utility_produces_clear_actionable_remediation_message() {
    let err = run_argv_bounded(
        &["spark-nonexistent-utility-binary-xyz987", "--status"],
        Duration::from_secs(1),
        &[],
    )
    .unwrap_err();
    assert!(matches!(err, ExecError::Unavailable { .. }));
    let plan = linux_plan("emptytrash").expect("linux emptytrash plan");
    let formatted = format_actionable_error("emptytrash", &plan, &err);
    assert!(formatted.contains("Cannot run system command `emptytrash`"));
    assert!(formatted.contains("unavailable"));
    assert!(formatted.contains("gio trash --empty"));

    const MISSING_CHAIN: &[&[&str]] = &[
        &["spark-missing-primary-bin"],
        &["spark-missing-fallback-bin"],
    ];
    let chain_plan = SystemExecPlan::CliFallbacks {
        candidates: MISSING_CHAIN,
        remediation: "Install required desktop helper.",
    };
    let chain_err = run_fallbacks_sync(MISSING_CHAIN, Duration::from_secs(1), &[]).unwrap_err();
    let msg = format_actionable_error("lock", &chain_plan, &chain_err);
    assert!(msg.contains("Install required desktop helper."));
}

#[cfg(unix)]
#[test]
fn bounded_runner_enforces_timeout_kill_on_drop_capture_cap_and_fallbacks() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().expect("tempdir");

    // 1. Timeout + kill-on-drop terminates a hung child promptly without hanging tests.
    let sleeper = tmp.path().join("hang-helper");
    std::fs::write(&sleeper, "#!/bin/sh\nexec sleep 30\n").expect("write sleeper");
    std::fs::set_permissions(&sleeper, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let sleeper_str = sleeper.to_string_lossy().into_owned();
    let t0 = Instant::now();
    let err = run_argv_bounded(&[&sleeper_str], Duration::from_millis(80), &[]).unwrap_err();
    assert!(
        matches!(err, ExecError::TimedOut { .. }),
        "expected TimedOut, got {err}"
    );
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "kill-on-drop took too long: {:?}",
        t0.elapsed()
    );

    // 2. Noisy subprocess output is capped to MAX_CAPTURE_BYTES (16 KiB) without pipe deadlock.
    let flooder = tmp.path().join("flood-helper");
    std::fs::write(
        &flooder,
        "#!/bin/sh\nhead -c 262144 /dev/zero | tr '\\0' 'A'\nhead -c 131072 /dev/zero | tr '\\0' 'E' >&2\n",
    )
    .expect("write flooder");
    std::fs::set_permissions(&flooder, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let flooder_str = flooder.to_string_lossy().into_owned();

    let out = run_argv_bounded(&[&flooder_str], Duration::from_secs(3), &[]).expect("flooder ok");
    assert!(out.success);
    assert_eq!(out.stdout.len(), MAX_CAPTURE_BYTES);
    assert!(out.stdout_truncated);
    assert_eq!(out.stderr.len(), MAX_CAPTURE_BYTES);
    assert!(out.stderr_truncated);

    // 3. Fallback chain advances past missing or non-zero candidates to the working utility,
    //    and shell metacharacters in arguments are never interpolated by a shell.
    let failing = tmp.path().join("fail-primary");
    std::fs::write(&failing, "#!/bin/sh\necho 'dbus unavailable' >&2\nexit 1\n").expect("fail");
    std::fs::set_permissions(&failing, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let marker = tmp.path().join("injected_marker");
    let echoer = tmp.path().join("echo-fallback");
    std::fs::write(&echoer, "#!/bin/sh\nprintf '%s' \"$1\"\n").expect("echoer");
    std::fs::set_permissions(&echoer, std::fs::Permissions::from_mode(0o755)).expect("chmod");

    let failing_str = failing.to_string_lossy().into_owned();
    let echoer_str = echoer.to_string_lossy().into_owned();
    let hostile_arg = format!("literal; touch {}; $(uname)", marker.display());
    let candidates: &[&[&str]] = &[
        &["spark-missing-candidate-0"],
        &[&failing_str],
        &[&echoer_str, &hostile_arg],
    ];
    let fallback_out =
        run_fallbacks_sync(candidates, Duration::from_secs(2), &[]).expect("fallback succeeded");
    assert_eq!(fallback_out.stdout, hostile_arg);
    assert!(
        !marker.exists(),
        "direct argv execution must never evaluate shell metacharacters"
    );
}

#[test]
fn cross_os_bilingual_aliases_and_long_cjk_queries_match_deterministically() {
    let cases = [
        ("dark mode", "system:theme"),
        ("night mode", "system:theme"),
        ("亮色模式", "system:theme"),
        ("切换暗黑模式", "system:theme"),
        ("lock workstation", "system:lock"),
        ("锁定电脑", "system:lock"),
        ("suspend", "system:sleep"),
        ("待机", "system:sleep"),
        ("息屏", "system:sleepdisplays"),
        ("monitor off", "system:sleepdisplays"),
        ("recycle bin", "system:emptytrash"),
        ("回收站", "system:emptytrash"),
        ("control panel", "system:settings"),
        ("control center", "system:settings"),
        ("控制中心", "system:settings"),
        ("refresh apps", "system:reload"),
    ];
    for (query, expected_id) in cases {
        let first = search_system_commands(query, 5);
        let second = search_system_commands(query, 5);
        assert!(
            !first.is_empty(),
            "expected system command match for `{query}`"
        );
        assert_eq!(
            first[0].id, expected_id,
            "unexpected top hit for `{query}`: {:?}",
            first[0].id
        );
        let ids1: Vec<&str> = first.iter().map(|i| i.id.as_str()).collect();
        let ids2: Vec<&str> = second.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids1, ids2, "non-deterministic ordering for `{query}`");
    }

    // Multi-KiB CJK and ASCII pastes clamp safely on UTF-8 boundaries without panicking.
    let huge_cjk = format!("深色模式{}", "系统主题测试".repeat(400));
    let clamped_hits = search_system_commands(&huge_cjk, 5);
    assert!(!clamped_hits.is_empty());
    assert_eq!(clamped_hits[0].id, "system:theme");
}
