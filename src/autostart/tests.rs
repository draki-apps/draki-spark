use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::*;

fn mac_home_path(suffix: &str) -> String {
    format!("/{}/{suffix}", "Users")
}

fn linux_home_path(suffix: &str) -> String {
    format!("/{}/{suffix}", "home")
}

#[derive(Default)]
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
            ..Self::default()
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
fn in_memory_autostart_configures_bundle_identifier_hidden_flag_and_poison_recovery() {
    let autostart = SparkAutostart::in_memory();
    assert_eq!(autostart.config().app_name(), SPARK_AUTOSTART_APP_ID);
    assert!(autostart.config().hidden());
    assert_eq!(autostart.config().effective_args(), vec!["--hidden"]);
    assert_eq!(autostart.query_status(), Ok(false));
    assert_eq!(autostart.set_enabled(true), Ok(true));
    assert_eq!(autostart.query_status(), Ok(true));
    assert_eq!(autostart.set_enabled(false), Ok(false));
    assert_eq!(autostart.query_status(), Ok(false));

    // Poisoning `app_handle` mutex must never panic `attach_app_handle` or `set_enabled`.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = autostart.app_handle.lock().unwrap();
        panic!("poison app_handle");
    }));
    assert!(autostart.app_handle.is_poisoned());
    assert_eq!(autostart.set_enabled(true), Ok(true));

    let missing_bin = mac_home_path("hidden_user/bin/spark");
    let unavailable = SparkAutostart::from_resolved(
        Err(format!("executable missing at {missing_bin}")),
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
    assert!(!should_start_hidden_from_args(["/opt/--hidden/spark"]));
    assert!(!should_start_hidden_from_args(["--minimized"]));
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
fn error_sanitization_redacts_single_quoted_verbatim_colon_and_smappservice_errors() {
    let secret_str = mac_home_path("alice_dev/Work/Spark Build/spark");
    let secret_path = Path::new(&secret_str);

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

    let codesign_err = AutostartError::InvalidExecutablePath {
        path: secret_path.to_path_buf(),
        reason: format!("bundle signature rejected for {}", secret_path.display()),
    };
    assert_eq!(
        sanitize_autostart_error(&codesign_err, Some(secret_path)),
        "bundle signature rejected for <app>"
    );

    let app_name_err = AutostartError::InvalidAppName {
        reason: format!(
            "identifier rejected at {}",
            mac_home_path("alice_dev/Spark.app")
        ),
    };
    assert_eq!(
        sanitize_autostart_error(&app_name_err, None),
        "invalid application identifier (identifier rejected at <path>)"
    );
    let arg_err = AutostartError::InvalidArg {
        reason: format!("NUL byte in {}", mac_home_path("alice_dev/arg")),
    };
    assert_eq!(
        sanitize_autostart_error(&arg_err, None),
        "invalid launch argument (NUL byte in <path>)"
    );
    assert_eq!(
        sanitize_autostart_error_text("   \n\t  ", None),
        "unknown autostart error"
    );

    // SMAppService error codes map to clear Login Items guidance without leaking internals.
    let sm_denied = AutostartError::BackendFailed {
        operation: "enable",
        message: "Failed to register app with SMAppService with status: 1".to_string(),
    };
    assert_eq!(
        sanitize_autostart_error(&sm_denied, None),
        "macOS Login Items permission is disabled for Spark in System Settings → General → Login Items"
    );
    let sm_unsigned = AutostartError::BackendFailed {
        operation: "enable",
        message: "Failed to register app with SMAppService with status: -67062".to_string(),
    };
    assert_eq!(
        sanitize_autostart_error(&sm_unsigned, None),
        "macOS Login Items requires a signed Spark.app bundle installed in /Applications"
    );

    let plist_p = mac_home_path("alice_dev/Library/LaunchAgents/dev.draki.spark.plist");
    let bin_p = mac_home_path("alice_dev/spark");
    let spaced_single = mac_home_path("alice_dev/My Apps/Spark.app");
    let linux_token = linux_home_path("carol/apps/dev.draki.spark.desktop");
    let io_err = AutostartError::BackendFailed {
        operation: "enable",
        message: format!(
            "Permission denied writing `{plist_p}`, path='{spaced_single}', target:{linux_token}, file://{bin_p}, \\\\?\\C:\\Users\\alice_dev\\spark.exe, or C:\\Users\\alice_dev\\spark.exe"
        ),
    };
    assert_eq!(
        sanitize_autostart_error(&io_err, None),
        "enable failed: Permission denied writing `<path>`, path='<path>', target:<path>, file://<path>, <path>, or <path>"
    );

    let linux_cfg = linux_home_path("carol/.config/autostart/dev.draki.spark.desktop");
    assert_eq!(
        sanitize_autostart_error_text(&format!("enable / disable rejected for {linux_cfg}"), None,),
        "enable / disable rejected for <path>"
    );
}

#[test]
fn set_enabled_and_plugin_share_backend_verify_config_and_emit_events() {
    let mut mock = MockAutostartBackend::new(false);
    mock.fail_enable = Some(format!(
        "denied creating {}",
        mac_home_path("bob_private/Library/LaunchAgents/dev.draki.spark.plist")
    ));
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
    let expected_cfg = (
        SPARK_AUTOSTART_APP_ID.to_string(),
        vec!["--hidden".to_string()],
    );
    assert_eq!(
        *backend.seen_configs.lock().unwrap(),
        vec![expected_cfg.clone(), expected_cfg],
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

    let mut disable_fail = MockAutostartBackend::new(true);
    disable_fail.fail_disable = Some(format!(
        "Operation not permitted: {}",
        mac_home_path("bob_private/plist")
    ));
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

    let mut query_fail = MockAutostartBackend::new(false);
    query_fail.fail_query = Some(format!(
        "stat failed on {}",
        mac_home_path("bob_private/Library/LaunchAgents")
    ));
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
