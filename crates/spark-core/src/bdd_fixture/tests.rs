use super::*;

#[test]
fn minimal_json_parses_with_all_defaults() {
    let runtime = BddFixtureRuntime::from_json("{}").unwrap();
    assert!(runtime.host_os().is_none());
    assert!(runtime.home_dir().is_none());
    assert!(runtime.apps().is_none());
    assert!(runtime.active_context().is_none());
    assert!(runtime.browser_tabs().is_none());
    assert!(runtime.permission_cards().is_none());
    assert!(runtime.ax_windows().is_none());
    assert!(runtime.ax_menus().is_none());
    assert!(!runtime.has_secrets());
    assert!(runtime.ocr_text().is_none());
    assert!(runtime.picked_color().is_none());
    assert!(runtime.clipboard_seed().is_empty());
    assert!(runtime.marks_seed().is_empty());
    assert!(runtime.recorded_actions().is_empty());
}

#[test]
fn from_file_loads_valid_json_and_errors_on_corrupt_or_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let ok_path = dir.path().join("fixture.json");
    std::fs::write(
        &ok_path,
        r##"{"ocr_text":"Hello Fixture","picked_color":"#12AB34"}"##,
    )
    .unwrap();
    let loaded = BddFixtureRuntime::from_file(&ok_path).unwrap();
    assert_eq!(loaded.ocr_text().as_deref(), Some("Hello Fixture"));
    assert_eq!(loaded.picked_color().as_deref(), Some("#12AB34"));

    let bad_path = dir.path().join("broken.json");
    std::fs::write(&bad_path, "{not valid json").unwrap();
    let parse_err = BddFixtureRuntime::from_file(&bad_path).err().unwrap();
    assert!(
        parse_err.to_string().contains("parse BDD fixture JSON"),
        "unexpected parse error: {parse_err:#}"
    );

    let missing_path = dir.path().join("does-not-exist.json");
    let read_err = BddFixtureRuntime::from_file(&missing_path).err().unwrap();
    assert!(
        read_err.to_string().contains("read BDD fixture"),
        "unexpected missing-file error: {read_err:#}"
    );
}

#[test]
fn exec_stubs_support_exact_contains_stateful_and_fallthrough() {
    let runtime = BddFixtureRuntime::new(BddFixture {
        exec_stubs: vec![
            FixtureExecStub {
                program: "docker".to_owned(),
                args_exact: Some(vec!["ps".to_owned()]),
                args_contains: Vec::new(),
                exit_code: 0,
                stdout: "web\tUp\n".to_owned(),
                stderr: String::new(),
                stateful_key: Some("docker-ps".to_owned()),
            },
            FixtureExecStub {
                program: "docker".to_owned(),
                args_exact: Some(vec!["ps".to_owned()]),
                args_contains: Vec::new(),
                exit_code: 0,
                stdout: "web\tExited\n".to_owned(),
                stderr: String::new(),
                stateful_key: Some("docker-ps".to_owned()),
            },
            FixtureExecStub {
                program: "kubectl".to_owned(),
                args_contains: vec!["get".to_owned(), "pods".to_owned()],
                args_exact: None,
                exit_code: 0,
                stdout: "api-0 Running\n".to_owned(),
                stderr: String::new(),
                stateful_key: None,
            },
        ],
        ..BddFixture::default()
    });

    let first = runtime
        .match_exec("docker", &["ps".to_owned()])
        .expect("first stateful hit");
    assert_eq!(first.stdout, "web\tUp\n");

    let second = runtime
        .match_exec("docker", &["ps".to_owned()])
        .expect("second stateful hit");
    assert_eq!(second.stdout, "web\tExited\n");

    let third = runtime
        .match_exec("docker", &["ps".to_owned()])
        .expect("clamped stateful hit");
    assert_eq!(third.stdout, "web\tExited\n");

    let k8s_args = vec![
        "-n".to_owned(),
        "prod".to_owned(),
        "get".to_owned(),
        "pods".to_owned(),
    ];
    let k8s = runtime
        .match_exec("kubectl", &k8s_args)
        .expect("args_contains hit");
    assert_eq!(k8s.stdout, "api-0 Running\n");

    assert!(runtime.match_exec("rg", &["needle".to_owned()]).is_none());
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
                args: vec!["ps".to_owned()],
                exit_code: 0,
            },
            RecordedAction::Exec {
                program: "docker".to_owned(),
                args: vec!["ps".to_owned()],
                exit_code: 0,
            },
            RecordedAction::Exec {
                program: "kubectl".to_owned(),
                args: k8s_args,
                exit_code: 0,
            },
        ]
    );
}

#[test]
fn nested_test_fixture_guards_restore_outer_state() {
    let outer = BddFixture {
        picked_color: Some("#112233".to_owned()),
        ..BddFixture::default()
    };
    let inner = BddFixture {
        picked_color: Some("#AABBCC".to_owned()),
        ..BddFixture::default()
    };

    with_test_fixture(outer, || {
        assert_eq!(active().unwrap().picked_color().as_deref(), Some("#112233"));
        with_test_fixture(inner, || {
            assert_eq!(active().unwrap().picked_color().as_deref(), Some("#AABBCC"));
        });
        assert_eq!(active().unwrap().picked_color().as_deref(), Some("#112233"));
    });
    assert!(SCOPED_FIXTURE.with(|slot| slot.borrow().is_none()));
}

#[test]
fn guard_unwinds_cleanly_on_panic_and_isolates_threads() {
    let fixture = BddFixture {
        picked_color: Some("#FF00AA".to_owned()),
        ..BddFixture::default()
    };

    let panicked = std::panic::catch_unwind(|| {
        with_test_fixture(fixture.clone(), || {
            let other_thread_scoped_empty =
                std::thread::spawn(|| SCOPED_FIXTURE.with(|slot| slot.borrow().is_none()))
                    .join()
                    .unwrap();
            assert!(
                other_thread_scoped_empty,
                "scoped fixture must not leak to other threads"
            );
            assert_eq!(active().unwrap().picked_color().as_deref(), Some("#FF00AA"));
            panic!("intentional unwind check");
        });
    });
    assert!(panicked.is_err());
    assert!(SCOPED_FIXTURE.with(|slot| slot.borrow().is_none()));
}

#[test]
fn host_os_and_home_dir_normalize_values() {
    for (raw, expected) in [
        ("macos", Some("macos")),
        ("  Darwin ", Some("macos")),
        ("MAC", Some("macos")),
        ("Linux", Some("linux")),
        ("windows", Some("windows")),
        ("WIN32", Some("windows")),
        ("freebsd", None),
        ("   ", None),
    ] {
        let runtime = BddFixtureRuntime::new(BddFixture {
            host_os: Some(raw.to_owned()),
            ..BddFixture::default()
        });
        assert_eq!(runtime.host_os(), expected, "raw={raw:?}");
    }

    let with_home =
        BddFixtureRuntime::from_json(r#"{"host_os":"darwin","home_dir":" /tmp/bdd-home "}"#)
            .unwrap();
    assert_eq!(with_home.host_os(), Some("macos"));
    assert_eq!(
        with_home.home_dir().as_deref(),
        Some(std::path::Path::new("/tmp/bdd-home"))
    );

    let blank_home = BddFixtureRuntime::from_json(r#"{"home_dir":"   "}"#).unwrap();
    assert!(blank_home.home_dir().is_none());
}
