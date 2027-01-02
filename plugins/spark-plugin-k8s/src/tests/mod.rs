mod cache;
mod fixtures;
mod host;
mod safety;

pub(crate) use fixtures::{sample_kubeconfig, sample_pods, sample_services};
pub(crate) use host::MockHost;

use spark_plugin_guest::ActionKind;

use super::actions::launch::{build_forward_args, validate_terminal_argv};
use super::actions::terminal::{HostOs, terminal_shell_command};
pub(crate) use super::execute::run_execute;
use super::model::{ForwardPayload, K8sView, KubeSnapshot, PortMapping};
use super::parse::{
    default_port_mapping, is_safe_k8s_token, parse_k8s_query, parse_kubeconfig,
    parse_namespace_lines, parse_pod_list, parse_service_list,
};
use super::query::run_query;
use crate::items::rows::items_from_contexts;
use crate::items::{items_from_forward_targets, items_from_pods};

pub(crate) fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_owned()).collect()
}

#[test]
fn parses_kubeconfig_current_context_and_names() {
    let parsed = parse_kubeconfig(sample_kubeconfig());
    assert_eq!(parsed.current_context, "prod");
    assert_eq!(
        parsed
            .contexts
            .iter()
            .map(|ctx| ctx.name.as_str())
            .collect::<Vec<_>>(),
        vec!["prod", "dev", "quoted"]
    );
    assert_eq!(parsed.contexts[0].cluster, "prod-cluster");
    assert_eq!(parsed.contexts[0].namespace, "payments");
    assert_eq!(parsed.contexts[1].namespace, "default");
    assert_eq!(parsed.contexts[2].namespace, "edge-ns");
    assert!(parsed.contexts.iter().all(|ctx| ctx.name != "prod-user"));
}

#[test]
fn mock_host_reads_kubeconfig_bytes() {
    let mut host = MockHost::with_config(sample_kubeconfig());
    let items = run_query(&host, host::query("ctx")).unwrap();
    let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
    assert!(titles.contains(&"prod"));
    assert!(titles.contains(&"dev"));
    assert!(titles.contains(&"quoted"));
    let active = items.iter().find(|item| item.title == "prod").unwrap();
    assert_eq!(active.badge.as_deref(), Some("● Active"));
    assert_eq!(
        host.reads.lock().expect("reads").clone(),
        vec!["/workspace/dev/.kube/config".to_owned()]
    );
    host.canceled = true;
    assert!(run_query(&host, host::query("ctx")).unwrap().is_empty());
}

#[test]
fn parses_pod_and_service_json() {
    let pods = parse_pod_list(sample_pods()).unwrap();
    let nginx = pods.iter().find(|pod| pod.name == "nginx").unwrap();
    assert_eq!(nginx.status, "Running");
    assert_eq!(nginx.ready, "1/1");
    assert_eq!(nginx.restarts, 3);
    assert_eq!(nginx.ip, "10.1.0.8");
    assert_eq!(nginx.ports, vec![80]);
    let broken = pods.iter().find(|pod| pod.name == "broken").unwrap();
    assert_eq!(broken.status, "CrashLoopBackOff");
    assert_eq!(broken.ready, "0/1");
    let services = parse_service_list(sample_services()).unwrap();
    assert_eq!(services[0].name, "api-gateway");
    assert_eq!(services[0].ports, vec![80, 443]);
    assert_eq!(services[1].ports, vec![5432]);
}

#[test]
fn privileged_ports_remap_by_8000() {
    assert_eq!(default_port_mapping(80).local, 8080);
    assert_eq!(default_port_mapping(443).local, 8443);
    assert_eq!(default_port_mapping(1023).local, 9023);
    assert_eq!(default_port_mapping(1024).local, 1024);
    assert_eq!(default_port_mapping(5432).local, 5432);
    let services = parse_service_list(sample_services()).unwrap();
    let pods = parse_pod_list(sample_pods()).unwrap();
    let targets = crate::items::collect_forward_targets(&services, &pods, None);
    assert!(targets.iter().any(|target| {
        target.kind == "svc" && target.name == "api-gateway" && target.mapping.local == 8080
    }));
    assert!(targets.iter().all(|target| target.name != "broken"));
}

#[test]
fn rejects_unsafe_names() {
    for token in ["-bad", "a b", "$(x)", "", "foo;rm", "web`id`"] {
        assert!(!is_safe_k8s_token(token), "{token}");
    }
    assert!(is_safe_k8s_token("prod"));
    assert!(is_safe_k8s_token("svc/api-gateway"));
    assert!(is_safe_k8s_token("pod/postgres-0"));
    let host = MockHost::with_config(sample_kubeconfig());
    let err = run_execute(&host, "use-context", r#"{"name":"-bad"}"#).unwrap_err();
    assert!(err.contains("invalid"), "{err}");
    let err = run_execute(&host, "exec", r#"{"pod":"a b"}"#).unwrap_err();
    assert!(err.contains("invalid"), "{err}");
    let err = run_execute(&host, "logs", r#"{"pod":"$(x)"}"#).unwrap_err();
    assert!(err.contains("invalid"), "{err}");
    let err = run_execute(
        &host,
        "port-forward",
        r#"{"target":"a/b/c","local":8080,"remote":80}"#,
    )
    .unwrap_err();
    assert!(err.contains("invalid"), "{err}");
    assert!(host.spawned.lock().expect("spawned").is_empty());
    assert!(host.commands.lock().expect("commands").is_empty());
}

#[test]
fn forward_argv_is_exact_and_namespace_flag_is_one_arg() {
    let forward = build_forward_args(&ForwardPayload {
        target: "svc/api".to_owned(),
        local: 8080,
        remote: 80,
    })
    .unwrap();
    assert_eq!(
        forward,
        owned(&["kubectl", "port-forward", "svc/api", "8080:80"])
    );
    assert!(validate_terminal_argv(&forward).is_ok());
    assert!(validate_terminal_argv(&owned(&["bash", "-c", "kubectl"])).is_err());
    assert!(validate_terminal_argv(&owned(&["kubectl", "exec", "bad;rm"])).is_err());

    let host = MockHost::with_config(sample_kubeconfig());
    run_execute(&host, "set-namespace", r#"{"name":"payments"}"#).unwrap_err();
    let recorded = host.commands.lock().expect("commands").clone();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].program, "kubectl");
    assert_eq!(
        recorded[0].args,
        owned(&["config", "set-context", "--current", "--namespace=payments"])
    );
    assert!(recorded[0].args.iter().all(|arg| !arg.contains(' ')));
    assert!(recorded[0].cwd.is_none());
    assert!(recorded[0].env.is_empty());
    assert!(recorded[0].stdin.is_none());
    assert_eq!(recorded[0].timeout_ms, Some(8_000));
}

#[test]
fn port_query_parser_and_terminal_argv_match_builtin() {
    let parsed = parse_k8s_query("pf api 9090:80");
    assert_eq!(parsed.view, K8sView::PortForward);
    assert_eq!(parsed.filter, "api");
    assert_eq!(
        parsed.port_mapping,
        Some(PortMapping {
            local: 9090,
            remote: 80
        })
    );
    assert!(parse_k8s_query("pf api 9090:80;rm").port_mapping.is_none());
    assert!(parse_k8s_query("").overview);
    assert_eq!(parse_k8s_query("端口转发").view, K8sView::PortForward);
    assert_eq!(parse_k8s_query("命名空间").view, K8sView::Namespaces);

    let argv = owned(&["kubectl", "exec", "-it", "nginx", "--", "sh"]);
    let macos = terminal_shell_command(HostOs::Macos, Some("kitty"), true, true, &argv);
    assert_eq!(macos.program, "osascript");
    assert!(macos.args[1].contains("kubectl exec -it nginx -- sh"));
    let gnome = terminal_shell_command(HostOs::Linux, None, true, false, &argv);
    assert_eq!(gnome.program, "gnome-terminal");
    assert_eq!(gnome.args[0], "--");
    assert_eq!(gnome.args[1], "kubectl");
    let cmd = terminal_shell_command(HostOs::Windows, None, false, false, &argv);
    assert_eq!(cmd.program, "cmd");
    assert_eq!(cmd.args[0], "/k");
}

#[test]
fn missing_kubectl_or_config_returns_a_guide() {
    let missing = MockHost::default();
    let items = run_query(&missing, host::query("")).unwrap();
    assert_eq!(items[0].id, "k8s:guide:kubeconfig-missing");

    let mut host = MockHost::with_config(sample_kubeconfig());
    host.fail_exec = Some("command not found: kubectl".to_owned());
    let items = run_query(&host, host::query("")).unwrap();
    assert!(
        items
            .iter()
            .any(|item| item.id == "k8s:guide:kubectl-missing"),
        "{:?}",
        items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn context_switch_refreshes_and_port_forward_copies_url() {
    let mut host = MockHost::with_config(sample_kubeconfig());
    host.exec_ok = true;
    let outcome = run_execute(&host, "use-context", r#"{"name":"prod"}"#).unwrap();
    assert!(!outcome.close_launcher);
    assert!(outcome.refresh_results);
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Switched k8s context to prod")
    );
    let ns = run_execute(&host, "set-namespace", r#"{"name":"kube-system"}"#).unwrap();
    assert_eq!(
        ns.toast.as_deref(),
        Some("Switched namespace to kube-system")
    );
    assert!(ns.refresh_results);

    host.os = "macos".to_owned();
    let forward = run_execute(
        &host,
        "port-forward",
        r#"{"target":"svc/api","local":8080,"remote":80}"#,
    )
    .unwrap();
    assert!(forward.close_launcher);
    assert_eq!(forward.copy_text.as_deref(), Some("http://127.0.0.1:8080"));
    assert_eq!(
        forward.toast.as_deref(),
        Some("Port-forwarding svc/api → localhost:8080")
    );
    let spawned = host.spawned.lock().expect("spawned").clone();
    assert_eq!(spawned[0].program, "osascript");
    assert!(spawned[0].args[1].contains("kubectl port-forward svc/api 8080:80"));
}

#[test]
fn namespace_lines_and_forward_rows_keep_safe_actions() {
    let names = parse_namespace_lines("default\nnamespace/kube-public\nbad;name\n-kube\n");
    assert_eq!(names, vec!["default".to_owned(), "kube-public".to_owned()]);
    let services = parse_service_list(sample_services()).unwrap();
    let pods = parse_pod_list(sample_pods()).unwrap();
    let targets = crate::items::collect_forward_targets(&services, &pods, None);
    let rows = items_from_forward_targets(&targets, "api");
    let gateway = rows
        .iter()
        .find(|item| item.title == "svc/api-gateway · 8080:80")
        .unwrap();
    assert!(gateway.secondary_actions.iter().any(|action| {
        action.label == "Copy Port-Forward Command"
            && action.target == "kubectl port-forward svc/api-gateway 8080:80"
    }));
    assert_eq!(gateway.primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(gateway.primary_action.id, "port-forward");

    let parsed = parse_kubeconfig(sample_kubeconfig());
    let contexts = items_from_contexts(&parsed.contexts, "prod", "prod");
    assert_eq!(contexts[0].title, "prod");
    let snapshot = KubeSnapshot {
        path: "/workspace/dev/.kube/config".to_owned(),
        display_path: "~/.kube/config".to_owned(),
        found: true,
        current_context: "prod".to_owned(),
        contexts: parsed.contexts,
    };
    let overview = items_from_pods(&snapshot, &pods, "", true);
    assert!(overview.iter().any(|item| item.title == "Context: prod"));
}
