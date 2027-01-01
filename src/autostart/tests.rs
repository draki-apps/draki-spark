use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::*;

struct MockAutostartBackend {
    enabled: AtomicBool,
    override_query: Option<bool>,
    fail_enable: Option<String>,
    fail_disable: Option<String>,
    fail_query: Option<String>,
    enable_calls: AtomicUsize,
    disable_calls: AtomicUsize,
    seen_configs: Mutex<Vec<(String, Vec<String>)>>,
}

impl MockAutostartBackend {
    fn new(initial: bool) -> Self {
        Self {
            enabled: AtomicBool::new(initial),
            override_query: None,
            fail_enable: None,
            fail_disable: None,
            fail_query: None,
            enable_calls: AtomicUsize::new(0),
            disable_calls: AtomicUsize::new(0),
            seen_configs: Mutex::new(Vec::new()),
        }
    }

    fn record_config(&self, config: &AutostartConfig) {
        self.seen_configs
            .lock()
            .expect("seen_configs mutex poisoned")
            .push((config.app_name().to_string(), config.effective_args()));
    }
}

impl AutostartBackend for MockAutostartBackend {
    fn enable(&self, config: &AutostartConfig) -> Result<(), AutostartError> {
        self.record_config(config);
        self.enable_calls.fetch_add(1, Ordering::Relaxed);
        if let Some(message) = &self.fail_enable {
            return Err(AutostartError::BackendFailed {
                operation: "enable",
                message: message.clone(),
            });
        }
        self.enabled.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn disable(&self, config: &AutostartConfig) -> Result<(), AutostartError> {
        self.record_config(config);
        self.disable_calls.fetch_add(1, Ordering::Relaxed);
        if let Some(message) = &self.fail_disable {
            return Err(AutostartError::BackendFailed {
                operation: "disable",
                message: message.clone(),
            });
        }
        self.enabled.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn is_enabled(&self, config: &AutostartConfig) -> Result<bool, AutostartError> {
        self.record_config(config);
        if let Some(message) = &self.fail_query {
            return Err(AutostartError::BackendFailed {
                operation: "is_enabled",
                message: message.clone(),
            });
        }
        if let Some(forced) = self.override_query {
            return Ok(forced);
        }
        Ok(self.enabled.load(Ordering::Relaxed))
    }
}

fn fixture_exe_path() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(r"C:\Program Files\Spark\spark.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/Applications/Spark.app/Contents/MacOS/spark")
    }
}

fn fixture_config() -> AutostartConfig {
    AutostartConfig::new(SPARK_AUTOSTART_APP_ID, fixture_exe_path())
        .expect("valid fixture autostart config")
        .with_hidden(true)
}

#[test]
fn in_memory_autostart_configures_bundle_identifier_and_hidden_flag() {
    let autostart = SparkAutostart::in_memory();
    assert_eq!(autostart.config().app_name(), SPARK_AUTOSTART_APP_ID);
    assert!(autostart.config().hidden());
    assert_eq!(autostart.config().effective_args(), vec!["--hidden"]);
    assert_eq!(autostart.query_status(), Ok(false));
    assert_eq!(autostart.set_enabled(true), Ok(true));
    assert_eq!(autostart.query_status(), Ok(true));
    assert_eq!(autostart.set_enabled(false), Ok(false));
    assert_eq!(autostart.query_status(), Ok(false));

    // Unresolved executable fallback fails gracefully on both query and toggle without panicking.
    let unavailable = SparkAutostart::from_resolved(
        Err("executable missing at /Users/hidden_user/bin/spark".to_string()),
        Arc::new(InMemoryAutostartBackend::new()),
    );
    assert_eq!(
        unavailable.query_status(),
        Err(AutostartSyncError::new(
            "is_enabled failed: executable missing at <path>"
        ))
    );
    assert_eq!(
        unavailable.set_enabled(true),
        Err(AutostartSyncError::new(
            "enable failed: executable missing at <path>"
        ))
    );
}

#[test]
fn cli_hidden_arg_detection_handles_hidden_minimized_and_os_arg_boundaries() {
    assert!(!should_start_hidden_from_args(std::iter::empty::<&str>()));
    assert!(!should_start_hidden_from_args(["spark"]));
    assert!(!should_start_hidden_from_args([
        "spark",
        "-psn_0_12345",
        "-NSDocumentRevisionsDebugMode",
        "YES",
    ]));
    // Binary path containing `--hidden` or `--minimized` in argv[0] must not trigger hidden startup.
    assert!(!should_start_hidden_from_args(["/opt/--hidden/spark"]));
    assert!(!should_start_hidden_from_args(["--minimized"]));
    // Prefix or key-value lookalike flags must not false-match.
    assert!(!should_start_hidden_from_args([
        "spark",
        "--hidden=false",
        "-hidden",
        "hidden",
        "--minimized=0",
    ]));
    assert!(should_start_hidden_from_args(["spark", "--hidden"]));
    assert!(should_start_hidden_from_args(["spark", "--minimized"]));
    assert!(should_start_hidden_from_args([
        "spark",
        "-psn_0_12345",
        "--hidden"
    ]));

    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let non_utf8 = OsString::from_vec(vec![0xff, 0xfe]);
        assert!(!should_start_hidden_from_args([
            OsString::from("spark"),
            non_utf8.clone(),
        ]));
        assert!(should_start_hidden_from_args([
            OsString::from("spark"),
            non_utf8,
            OsString::from("--hidden"),
        ]));
    }
}

#[test]
fn error_sanitization_strips_configured_unix_windows_uri_and_quoted_paths() {
    let secret_path = Path::new("/Users/alice_dev/Work/Spark Build/spark");

    let missing_err = AutostartError::BackendFailed {
        operation: "enable",
        message: format!("app path doesn't exist: {}", secret_path.display()),
    };
    assert_eq!(
        sanitize_autostart_error(&missing_err, Some(secret_path)),
        "application executable was not found (run Spark from an installed app bundle)"
    );
    let relative_err = AutostartError::InvalidExecutablePath {
        path: PathBuf::from("target/debug/spark"),
        reason: "executable path must be absolute: target/debug/spark".to_string(),
    };
    assert_eq!(
        sanitize_autostart_error(&relative_err, None),
        "application executable path must be absolute"
    );

    // Non-shortcut error containing multi-word `configured_path` with spaces redacts to `<app>`.
    let codesign_err = AutostartError::InvalidExecutablePath {
        path: secret_path.to_path_buf(),
        reason: format!("bundle signature rejected for {}", secret_path.display()),
    };
    assert_eq!(
        sanitize_autostart_error(&codesign_err, Some(secret_path)),
        "bundle signature rejected for <app>"
    );

    let app_name_err = AutostartError::InvalidAppName {
        reason: "identifier rejected at /Users/alice_dev/Spark.app".to_string(),
    };
    assert_eq!(
        sanitize_autostart_error(&app_name_err, None),
        "invalid application identifier (identifier rejected at <path>)"
    );
    let arg_err = AutostartError::InvalidArg {
        reason: "NUL byte in /Users/alice_dev/arg".to_string(),
    };
    assert_eq!(
        sanitize_autostart_error(&arg_err, None),
        "invalid launch argument (NUL byte in <path>)"
    );
    assert_eq!(
        sanitize_autostart_error_text("   \n\t  ", None),
        "unknown autostart error"
    );

    let io_err = AutostartError::BackendFailed {
        operation: "enable",
        message:
            "Permission denied writing `/Users/alice_dev/Library/LaunchAgents/dev.draki.spark.plist`, path=/Users/alice_dev/spark, file:///Users/alice_dev/spark, or C:\\Users\\alice_dev\\spark.exe"
                .to_string(),
    };
    assert_eq!(
        sanitize_autostart_error(&io_err, None),
        "enable failed: Permission denied writing `<path>`, path=<path>, file://<path>, or <path>"
    );

    // Plain prose slashes surrounded by spaces remain intact while paths are redacted.
    assert_eq!(
        sanitize_autostart_error_text(
            "enable / disable rejected for /home/carol/.config/autostart/dev.draki.spark.desktop",
            None,
        ),
        "enable / disable rejected for <path>"
    );
}

#[test]
fn set_enabled_and_plugin_share_backend_verify_config_and_emit_events() {
    let mut mock = MockAutostartBackend::new(false);
    mock.fail_enable = Some(
        "denied creating /Users/bob_private/Library/LaunchAgents/dev.draki.spark.plist".to_string(),
    );
    let backend = Arc::new(mock);
    let autostart = SparkAutostart::new(fixture_config(), backend.clone());

    let lifecycle = draki_runtime::AppLifecycle::with_target_and_capacity(
        "Spark",
        SPARK_AUTOSTART_APP_ID,
        draki_runtime::EngineKind::Gpui,
        draki_runtime::TargetPlatform::Macos,
        16,
    );
    let cmd_rx = lifecycle.command_receiver();
    autostart.attach_app_handle(lifecycle.handle());

    let err = autostart
        .set_enabled(true)
        .expect_err("simulated OS enable failure must return error");
    assert_eq!(err.message, "enable failed: denied creating <path>");
    assert_eq!(autostart.query_status(), Ok(false));
    assert_eq!(backend.enable_calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        *backend.seen_configs.lock().unwrap(),
        vec![
            (
                SPARK_AUTOSTART_APP_ID.to_string(),
                vec!["--hidden".to_string()]
            ),
            (
                SPARK_AUTOSTART_APP_ID.to_string(),
                vec!["--hidden".to_string()]
            ),
        ]
    );
    match cmd_rx
        .try_recv()
        .expect("enable error plugin event emitted")
    {
        draki_runtime::AppCommand::Plugin(ev) => {
            assert_eq!(ev.plugin, PLUGIN_NAME);
            assert_eq!(ev.kind, EVENT_ERROR);
            assert_eq!(ev.payload, "enable failed: denied creating <path>");
        }
        other => panic!("expected error PluginEvent, got {other:?}"),
    }

    // Disable failure preserves enabled=true, formats exact message, and emits EVENT_ERROR.
    let mut disable_fail = MockAutostartBackend::new(true);
    disable_fail.fail_disable = Some("Operation not permitted: /Users/bob_private/plist".into());
    let disable_backend = Arc::new(disable_fail);
    let disable_autostart = SparkAutostart::new(fixture_config(), disable_backend.clone());
    disable_autostart.attach_app_handle(lifecycle.handle());
    let disable_err = disable_autostart
        .set_enabled(false)
        .expect_err("simulated OS disable failure must return error");
    assert_eq!(
        disable_err.message,
        "disable failed: Operation not permitted: <path>"
    );
    assert_eq!(disable_autostart.query_status(), Ok(true));
    assert_eq!(disable_backend.disable_calls.load(Ordering::Relaxed), 1);
    match cmd_rx
        .try_recv()
        .expect("disable error plugin event emitted")
    {
        draki_runtime::AppCommand::Plugin(ev) => {
            assert_eq!(ev.plugin, PLUGIN_NAME);
            assert_eq!(ev.kind, EVENT_ERROR);
            assert_eq!(
                ev.payload,
                "disable failed: Operation not permitted: <path>"
            );
        }
        other => panic!("expected disable error PluginEvent, got {other:?}"),
    }

    // Query failure and post-enable OS drift (Task Manager / Login Item disabled immediately).
    let mut query_fail = MockAutostartBackend::new(false);
    query_fail.fail_query = Some("stat failed on /Users/bob_private/Library/LaunchAgents".into());
    let query_autostart = SparkAutostart::new(fixture_config(), Arc::new(query_fail));
    assert_eq!(
        query_autostart.query_status(),
        Err(AutostartSyncError::new(
            "is_enabled failed: stat failed on <path>"
        ))
    );

    let mut drifted = MockAutostartBackend::new(false);
    drifted.override_query = Some(false);
    let drifted_autostart = SparkAutostart::new(fixture_config(), Arc::new(drifted));
    assert_eq!(drifted_autostart.set_enabled(true), Ok(false));

    // Shared backend emits both enabled=true and enabled=false status events with no leftovers.
    let working_backend = Arc::new(InMemoryAutostartBackend::new());
    let shared = SparkAutostart::new(fixture_config(), working_backend);
    shared.attach_app_handle(lifecycle.handle());
    let plugin = shared.plugin();
    assert_eq!(shared.set_enabled(true), Ok(true));
    assert!(plugin.is_enabled().expect("query via Draki plugin"));
    assert_eq!(shared.set_enabled(false), Ok(false));
    assert!(!plugin.is_enabled().expect("query via Draki plugin"));
    for expected in [true, false] {
        match cmd_rx.try_recv().expect("status plugin event emitted") {
            draki_runtime::AppCommand::Plugin(ev) => {
                assert_eq!(ev.plugin, PLUGIN_NAME);
                assert_eq!(ev.kind, EVENT_STATUS);
                let status: AutostartStatus = serde_json::from_str(&ev.payload).unwrap();
                assert_eq!(status.app_name, SPARK_AUTOSTART_APP_ID);
                assert_eq!(status.enabled, expected);
            }
            other => panic!("expected status PluginEvent, got {other:?}"),
        }
    }
    assert!(cmd_rx.try_recv().is_err());
}
