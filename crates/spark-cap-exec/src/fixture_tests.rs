use std::sync::Arc;

use spark_core::bdd_fixture::{
    BddFixture, BddFixtureRuntime, FixtureExecStub, RecordedAction, with_test_fixture_async,
};
use tokio_util::sync::CancellationToken;

use crate::{ExecPolicy, ExecRequest, exec_command, spawn_detached};

#[tokio::test]
async fn bdd_fixture_stubs_commands_and_falls_through_when_unstubbed() {
    let runtime = Arc::new(BddFixtureRuntime::new(BddFixture {
        exec_stubs: vec![
            FixtureExecStub {
                program: "docker".to_owned(),
                args_exact: Some(vec!["ps".to_owned()]),
                args_contains: Vec::new(),
                exit_code: 0,
                stdout: "container-a\tUp\n".to_owned(),
                stderr: String::new(),
                stateful_key: None,
            },
            FixtureExecStub {
                program: "docker".to_owned(),
                args_contains: vec!["restart".to_owned()],
                args_exact: None,
                exit_code: 0,
                stdout: "restarted\n".to_owned(),
                stderr: String::new(),
                stateful_key: None,
            },
        ],
        ..BddFixture::default()
    }));

    with_test_fixture_async(Arc::clone(&runtime), async {
        let policy = ExecPolicy::new(["docker", "echo", "spark-definitely-missing-cmd"]);
        let cancel = CancellationToken::new();

        let out = exec_command(&policy, &ExecRequest::new("docker").arg("ps"), &cancel)
            .await
            .unwrap();
        assert!(out.ok);
        assert_eq!(out.exit_code, 0);
        assert_eq!(out.stdout, "container-a\tUp\n");
        assert!(!out.truncated);

        spawn_detached(
            &policy,
            &ExecRequest::new("docker").arg("restart").arg("api"),
            &cancel,
        )
        .await
        .unwrap();

        let denied = exec_command(
            &ExecPolicy::new(["echo"]),
            &ExecRequest::new("docker").arg("ps"),
            &cancel,
        )
        .await
        .unwrap_err();
        assert!(denied.to_string().contains("not allowlisted"));

        // Cross-platform fallthrough verification: unstubbed allowlisted command resolves on PATH.
        let missing = exec_command(
            &policy,
            &ExecRequest::new("spark-definitely-missing-cmd"),
            &cancel,
        )
        .await
        .unwrap_err();
        assert!(
            missing.to_string().contains("command not found"),
            "unexpected fallthrough error: {missing}"
        );

        #[cfg(unix)]
        {
            let real = exec_command(
                &policy,
                &ExecRequest::new("echo").arg("real-fallthrough"),
                &cancel,
            )
            .await
            .unwrap();
            assert_eq!(real.stdout, "real-fallthrough\n");
        }
    })
    .await;

    assert_eq!(
        runtime.recorded_actions(),
        vec![
            RecordedAction::Exec {
                program: "docker".to_owned(),
                args: vec!["ps".to_owned()],
                exit_code: 0,
            },
            RecordedAction::Exec {
                program: "docker".to_owned(),
                args: vec!["restart".to_owned(), "api".to_owned()],
                exit_code: 0,
            },
        ]
    );
}

#[tokio::test]
async fn bdd_fixture_preserves_nonzero_exit_utf8_truncation_and_cancellation() {
    let runtime = Arc::new(BddFixtureRuntime::new(BddFixture {
        exec_stubs: vec![
            FixtureExecStub {
                program: "kubectl".to_owned(),
                args_exact: Some(vec!["fail".to_owned()]),
                args_contains: Vec::new(),
                exit_code: 2,
                stdout: "你好世界".to_owned(),
                stderr: "boom\n".to_owned(),
                stateful_key: None,
            },
            FixtureExecStub {
                program: "kubectl".to_owned(),
                args_exact: Some(vec!["ok".to_owned()]),
                args_contains: Vec::new(),
                exit_code: 0,
                stdout: "ok\n".to_owned(),
                stderr: String::new(),
                stateful_key: None,
            },
        ],
        ..BddFixture::default()
    }));

    with_test_fixture_async(Arc::clone(&runtime), async {
        let policy = ExecPolicy::new(["kubectl"]);

        // Pre-cancelled token takes precedence over a matching stub and records no action.
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        let err = exec_command(&policy, &ExecRequest::new("kubectl").arg("ok"), &cancelled)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("cancelled"));
        let spawn_err = spawn_detached(&policy, &ExecRequest::new("kubectl").arg("ok"), &cancelled)
            .await
            .unwrap_err();
        assert!(spawn_err.to_string().contains("cancelled"));
        assert!(runtime.recorded_actions().is_empty());

        // Non-zero exit code, stderr, and multibyte UTF-8 safe truncation at 5 bytes ("你" = 3 bytes).
        let out = exec_command(
            &policy,
            &ExecRequest::new("kubectl").arg("fail").max_output_bytes(5),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert!(!out.ok);
        assert_eq!(out.exit_code, 2);
        assert!(out.truncated);
        assert_eq!(out.stdout, "你");
        assert_eq!(out.stderr, "boom\n");
    })
    .await;

    assert_eq!(
        runtime.recorded_actions(),
        vec![RecordedAction::Exec {
            program: "kubectl".to_owned(),
            args: vec!["fail".to_owned()],
            exit_code: 2,
        }]
    );
}
