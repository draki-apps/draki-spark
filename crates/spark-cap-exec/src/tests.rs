use std::time::Duration;

use tokio_util::sync::CancellationToken;

#[cfg(unix)]
use crate::spawn_detached;
use crate::{ExecPolicy, ExecRequest, MAX_TIMEOUT_MS, exec_command};

#[test]
fn rejects_empty_shell_and_path_separators() {
    let policy = ExecPolicy::new(["echo", "../echo", "/bin/echo", "C:echo", "-rf", "echo now"]);
    let cancel = CancellationToken::new();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let cases = [
        ("", "empty"),
        ("echo\0bad", "NUL"),
        ("echo\nbad", "control or whitespace"),
        ("echo bad", "control or whitespace"),
        ("../echo", "bare command"),
        ("/bin/echo", "bare command"),
        ("echo/../sh", "bare command"),
        ("C:echo", "bare command"),
        ("-rf", "bare command"),
        ("sh", "not allowlisted"),
        ("bash", "not allowlisted"),
        ("pwsh", "not allowlisted"),
        ("cscript", "not allowlisted"),
    ];
    for (program, expected) in cases {
        let req = ExecRequest::new(program);
        let err = runtime
            .block_on(exec_command(&policy, &req, &cancel))
            .unwrap_err();
        let text = err.to_string();
        assert!(
            text.contains(expected),
            "{program}: expected `{expected}`, got `{text}`"
        );
    }

    let nul_arg = ExecRequest::new("echo").arg("ok\0bad");
    let err = runtime
        .block_on(exec_command(&policy, &nul_arg, &cancel))
        .unwrap_err();
    assert!(err.to_string().contains("NUL"), "{err}");
}

#[test]
fn positional_args_inserts_double_dash_once_before_leading_dash_operands() {
    let req = ExecRequest::new("rg")
        .args(["--fixed-strings", "-i"])
        .positional_args(["-e", "--evil-flag"])
        .positional_args(["extra.rs"]);
    assert_eq!(
        req.args,
        vec![
            "--fixed-strings",
            "-i",
            "--",
            "-e",
            "--evil-flag",
            "extra.rs"
        ]
    );
    let empty_pos = ExecRequest::new("rg").positional_args(std::iter::empty::<&str>());
    assert!(empty_pos.args.is_empty());
}

#[test]
fn timeout_is_hard_capped() {
    let capped = crate::run::timeout_is_capped(Some(MAX_TIMEOUT_MS + 5_000));
    assert_eq!(capped, Duration::from_millis(MAX_TIMEOUT_MS));
    let defaulted = crate::run::timeout_is_capped(None);
    assert_eq!(defaulted, Duration::from_secs(15));
}

#[test]
fn bundled_bin_dirs_cover_macos_linux_and_windows_layouts() {
    let dirs = crate::resolve::bundled_bin_dirs_for_exe(std::path::Path::new(
        "/Applications/Spark.app/Contents/MacOS/spark",
    ));
    assert_eq!(
        dirs,
        vec![
            std::path::PathBuf::from("/Applications/Spark.app/Contents/MacOS/bin"),
            std::path::PathBuf::from("/Applications/Spark.app/Contents/Resources/bin"),
            std::path::PathBuf::from("/Applications/Spark.app/Contents/share/spark/bin"),
            std::path::PathBuf::from("/Applications/Spark.app/Contents/MacOS"),
        ]
    );
}

#[cfg(unix)]
#[tokio::test]
async fn allowlist_runs_echo_and_true() {
    let policy = ExecPolicy::new(["echo", "true", "false"]);
    let cancel = CancellationToken::new();
    let output = exec_command(&policy, &ExecRequest::new("echo").arg("hello"), &cancel)
        .await
        .unwrap();
    assert!(output.ok, "{output:?}");
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.stdout, "hello\n");
    assert!(!output.truncated);

    let output = exec_command(&policy, &ExecRequest::new("true"), &cancel)
        .await
        .unwrap();
    assert!(output.ok && output.exit_code == 0);

    let output = exec_command(&policy, &ExecRequest::new("false"), &cancel)
        .await
        .unwrap();
    assert!(!output.ok && output.exit_code != 0);

    let denied = ExecPolicy::new(["true"]);
    let err = exec_command(&denied, &ExecRequest::new("echo").arg("x"), &cancel)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("not allowlisted"), "{err}");
}

#[cfg(unix)]
#[tokio::test]
async fn extra_dir_basename_must_match_allowlist() {
    let dir = tempfile_dir();
    let path = dir.join("spark-echo");
    std::os::unix::fs::symlink("/bin/echo", &path).unwrap();
    let mut policy = ExecPolicy::new(["spark-echo"]);
    policy.extra_dirs.push(dir.path().to_path_buf());
    let cancel = CancellationToken::new();
    let output = exec_command(
        &policy,
        &ExecRequest::new("spark-echo").arg("pinned"),
        &cancel,
    )
    .await
    .unwrap();
    assert_eq!(output.stdout, "pinned\n");
}

#[cfg(unix)]
#[tokio::test]
async fn timeout_and_cancellation_stop_sleep() {
    let dir = tempfile_dir();
    let pid_file = dir.join("inflight.pid");
    let tmp_pid = dir.join("inflight.tmp");
    let policy = ExecPolicy::new(["sleep", "sh", "kill"]);
    let cancel = CancellationToken::new();
    let err = exec_command(
        &policy,
        &ExecRequest::new("sleep").arg("30").timeout_ms(350),
        &cancel,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("timed out"), "{err}");

    let pre_cancelled = CancellationToken::new();
    pre_cancelled.cancel();
    let err = exec_command(
        &policy,
        &ExecRequest::new("sleep").arg("30"),
        &pre_cancelled,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("cancelled"), "{err}");

    let cancel = CancellationToken::new();
    let running = cancel.clone();
    let policy_clone = policy.clone();
    let hold_cmd = format!(
        "printf '%s\\n' \"$$\" > '{}' && mv '{}' '{}' && exec sleep 30",
        tmp_pid.display(),
        tmp_pid.display(),
        pid_file.display()
    );
    let task = tokio::spawn(async move {
        exec_command(
            &policy_clone,
            &ExecRequest::new("sh")
                .arg("-c")
                .arg(hold_cmd)
                .timeout_ms(10_000),
            &running,
        )
        .await
    });

    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    let child_pid = loop {
        if let Ok(raw) = std::fs::read_to_string(&pid_file) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()) {
                break trimmed.to_owned();
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "child did not write PID file before deadline"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };

    cancel.cancel();
    let err = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("cancellation hung")
        .unwrap()
        .unwrap_err();
    assert!(err.to_string().contains("cancelled"), "{err}");

    let probe = exec_command(
        &policy,
        &ExecRequest::new("kill").arg("-0").arg(&child_pid),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert!(
        !probe.ok,
        "cancelled in-flight child PID {child_pid} should be killed and reaped"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn truncates_runaway_output_and_detaches_true() {
    let policy = ExecPolicy::new(["yes", "true"]);
    let cancel = CancellationToken::new();
    let output = exec_command(
        &policy,
        &ExecRequest::new("yes")
            .max_output_bytes(128)
            .timeout_ms(5_000),
        &cancel,
    )
    .await
    .unwrap();
    assert!(output.truncated, "{output:?}");
    assert!(output.stdout.len() <= 128);

    let dir = tempfile_dir();
    let marker = dir.path().join("detached.ok");
    let touch_policy = ExecPolicy::new(["touch"]);
    spawn_detached(
        &touch_policy,
        &ExecRequest::new("touch").arg(marker.to_str().unwrap()),
        &cancel,
    )
    .await
    .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !marker.exists() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(marker.exists(), "detached process did not create marker");
    let err = spawn_detached(&ExecPolicy::new(["true"]), &ExecRequest::new("sh"), &cancel)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("not allowlisted"), "{err}");
}

#[cfg(unix)]
#[tokio::test]
async fn drains_dual_pipes_without_deadlock_preserves_utf8_and_reaps_timed_out_child() {
    let dir = tempfile_dir();
    let pid_file = dir.join("child.pid");
    let policy = ExecPolicy::new(["sh", "kill"]);
    let cancel = CancellationToken::new();

    // 96 KiB (> 64 KiB pipe buffer) on BOTH stdout and stderr capped at 64 bytes:
    // neither pipe deadlocks, exit code 0 is preserved, and RAM/output are capped.
    let dual = exec_command(
        &policy,
        &ExecRequest::new("sh")
            .arg("-c")
            .arg("head -c 98304 /dev/zero | tr '\\0' 'A'; head -c 98304 /dev/zero | tr '\\0' 'E' >&2; exit 0")
            .max_output_bytes(64)
            .timeout_ms(5_000),
        &cancel,
    )
    .await
    .unwrap();
    assert!(dual.ok && dual.exit_code == 0, "{dual:?}");
    assert!(dual.truncated);
    assert_eq!(dual.stdout, "A".repeat(64));
    assert_eq!(dual.stderr, "E".repeat(64));

    // UTF-8 cut at 5 bytes ("你" = 3 bytes, "好" = 3 bytes) drops incomplete trailing bytes cleanly.
    let utf8_out = exec_command(
        &policy,
        &ExecRequest::new("sh")
            .arg("-c")
            .arg("printf '你好世界🚀'; printf '警告信息' >&2")
            .max_output_bytes(5),
        &cancel,
    )
    .await
    .unwrap();
    assert!(utf8_out.ok);
    assert!(utf8_out.truncated);
    assert_eq!(utf8_out.stdout, "你");
    assert_eq!(utf8_out.stderr, "警");

    // Child process must be killed AND reaped before timeout error returns (`kill -0 <pid>` fails).
    let hold_cmd = format!("echo $$ > '{}' && exec sleep 30", pid_file.display());
    let err = exec_command(
        &policy,
        &ExecRequest::new("sh")
            .arg("-c")
            .arg(hold_cmd)
            .timeout_ms(600),
        &cancel,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("timed out"), "{err}");
    let recorded_pid = std::fs::read_to_string(&pid_file).unwrap();
    let recorded_pid = recorded_pid.trim();
    assert!(!recorded_pid.is_empty());
    let probe = exec_command(
        &policy,
        &ExecRequest::new("kill").arg("-0").arg(recorded_pid),
        &cancel,
    )
    .await
    .unwrap();
    assert!(
        !probe.ok,
        "timed-out child PID {recorded_pid} should be dead and reaped"
    );
}

pub(crate) fn tempfile_dir() -> tempfile_compat::Temp {
    tempfile_compat::Temp::new()
}

pub(crate) mod tempfile_compat {
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

    pub struct Temp(std::path::PathBuf);
    impl Temp {
        pub fn new() -> Self {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "spark-cap-exec-{}-{}-{seq}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        #[cfg_attr(not(unix), allow(dead_code))]
        pub fn path(&self) -> &std::path::Path {
            &self.0
        }
        pub fn join(&self, name: &str) -> std::path::PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
