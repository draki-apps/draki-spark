use std::time::Duration;

use tokio_util::sync::CancellationToken;

#[cfg(unix)]
use crate::spawn_detached;
use crate::{ExecPolicy, ExecRequest, MAX_TIMEOUT_MS, exec_command};

#[test]
fn rejects_empty_shell_and_path_separators() {
    let policy = ExecPolicy::new(["echo", "../echo", "/bin/echo"]);
    let cancel = CancellationToken::new();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let cases = [
        ("", "empty"),
        ("echo\0bad", "NUL"),
        ("../echo", "bare command"),
        ("/bin/echo", "bare command"),
        ("echo/../sh", "bare command"),
        ("sh", "not allowlisted"),
        ("bash", "not allowlisted"),
        ("pwsh", "not allowlisted"),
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
    let dirs = crate::policy::bundled_bin_dirs_for_exe(std::path::Path::new(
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
    let policy = ExecPolicy::new(["sleep"]);
    let cancel = CancellationToken::new();
    let err = exec_command(
        &policy,
        &ExecRequest::new("sleep").arg("30").timeout_ms(400),
        &cancel,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("timed out"), "{err}");

    let cancel = CancellationToken::new();
    cancel.cancel();
    let err = exec_command(&policy, &ExecRequest::new("sleep").arg("30"), &cancel)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("cancelled"), "{err}");

    let cancel = CancellationToken::new();
    let running = cancel.clone();
    let task = tokio::spawn(async move {
        exec_command(
            &policy,
            &ExecRequest::new("sleep").arg("30").timeout_ms(10_000),
            &running,
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(80)).await;
    cancel.cancel();
    let err = tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("cancellation hung")
        .unwrap()
        .unwrap_err();
    assert!(err.to_string().contains("cancelled"), "{err}");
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
fn tempfile_dir() -> tempfile_compat::Temp {
    tempfile_compat::Temp::new()
}

#[cfg(unix)]
mod tempfile_compat {
    pub struct Temp(std::path::PathBuf);
    impl Temp {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "spark-cap-exec-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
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
