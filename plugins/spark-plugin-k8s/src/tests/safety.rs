use super::host::MockHost;
use super::{owned, run_execute, sample_kubeconfig};
use crate::actions::{build_exec_args, get_json_args};
use crate::parse::require_forward_target;

#[test]
fn exec_spawn_uses_only_allowlisted_terminal_program() {
    let mut host = MockHost::with_config(sample_kubeconfig());
    host.os = "linux".to_owned();
    run_execute(&host, "exec", r#"{"pod":"nginx"}"#).unwrap();
    let spawned = host.spawned.lock().expect("spawned").clone();
    assert_eq!(spawned[0].program, "gnome-terminal");
    assert_eq!(
        spawned[0].args,
        owned(&["--", "kubectl", "exec", "-it", "nginx", "--", "sh"])
    );
    assert_eq!(build_exec_args("nginx").unwrap()[0], "kubectl");
}

#[test]
fn forward_target_rejects_extra_slash_and_unknown_kind() {
    assert!(require_forward_target("svc/api").is_ok());
    assert!(require_forward_target("pod/nginx").is_ok());
    assert!(require_forward_target("deploy/api").is_err());
    assert!(require_forward_target("svc/a/b").is_err());
    assert!(require_forward_target("svc/").is_err());
    assert!(require_forward_target("-svc/api").is_err());
}

#[test]
fn unsafe_namespace_is_not_passed_as_flag() {
    let args = get_json_args("pods", Some("bad;ns"));
    assert!(args.iter().all(|arg| !arg.contains(';')));
    assert!(!args.iter().any(|arg| arg == "-n"));
    let safe = get_json_args("pods", Some("payments"));
    assert_eq!(
        safe,
        owned(&["get", "pods", "-n", "payments", "-o", "json"])
    );
}

#[test]
fn canceled_execute_does_not_spawn() {
    let mut host = MockHost::with_config(sample_kubeconfig());
    host.canceled = true;
    let err = run_execute(&host, "use-context", r#"{"name":"prod"}"#).unwrap_err();
    assert_eq!(err, "canceled");
    assert!(host.commands.lock().expect("commands").is_empty());
}

#[test]
fn nonzero_kubectl_exit_is_an_error() {
    let host = MockHost::with_config(sample_kubeconfig());
    let err = run_execute(&host, "use-context", r#"{"name":"prod"}"#).unwrap_err();
    assert!(err.contains("kubectl exited"), "{err}");
}

#[test]
fn port_zero_is_rejected() {
    let host = MockHost::with_config(sample_kubeconfig());
    let err = run_execute(
        &host,
        "port-forward",
        r#"{"target":"pod/nginx","local":0,"remote":80}"#,
    )
    .unwrap_err();
    assert!(err.contains("invalid"), "{err}");
    assert!(host.spawned.lock().expect("spawned").is_empty());
}
