use std::sync::atomic::Ordering;

use super::host::{MockHost, query};
use super::{run_execute, sample_kubeconfig, sample_pods};
use crate::actions::validate_exec_request;
use crate::cache::CACHE_TTL_MS;
use crate::items::truncate_chars;
use crate::query::run_query;
use crate::snapshot::shorten_with_home;

#[test]
fn pod_listing_caches_in_kv_and_invalidates_on_refresh_and_context_switch() {
    let mut host = MockHost::with_config(sample_kubeconfig());
    host.exec_ok = true;
    host.stdout_override = Some(sample_pods().to_owned());

    let initial = run_query(&host, query("nginx")).unwrap();
    assert!(initial.iter().any(|item| item.title == "nginx"));
    assert_eq!(host.commands.lock().expect("commands").len(), 1);

    // Next filter keystroke within TTL hits KV without spawning `kubectl`.
    host.now_ms
        .store(1_000 + CACHE_TTL_MS / 2, Ordering::Relaxed);
    let second = run_query(&host, query("postgres")).unwrap();
    assert!(second.iter().any(|item| item.title == "postgres-0"));
    assert_eq!(host.commands.lock().expect("commands").len(), 1);

    // Explicit `refresh` action invalidates cache and requests refresh.
    let refresh = run_execute(&host, "refresh", "refresh").unwrap();
    assert!(refresh.refresh_results);
    assert!(!refresh.close_launcher);

    run_query(&host, query("nginx")).unwrap();
    assert_eq!(host.commands.lock().expect("commands").len(), 2);

    // Context switch invalidates cached pods immediately.
    run_execute(&host, "use-context", r#"{"name":"dev"}"#).unwrap();
    assert_eq!(
        host.kv
            .lock()
            .expect("kv")
            .get("cache:pods:v1")
            .map(String::as_str),
        Some("")
    );

    // Re-populate cache, confirm in-TTL hit, then verify `set-namespace` invalidation.
    run_query(&host, query("nginx")).unwrap();
    let count_cached = host.commands.lock().expect("commands").len();
    run_query(&host, query("postgres")).unwrap();
    assert_eq!(host.commands.lock().expect("commands").len(), count_cached);

    run_execute(&host, "set-namespace", r#"{"name":"staging"}"#).unwrap();
    assert_eq!(
        host.kv
            .lock()
            .expect("kv")
            .get("cache:pods:v1")
            .map(String::as_str),
        Some("")
    );

    // External kubeconfig context switch (`prod` -> `dev`) misses scoped cache without `refresh`.
    run_query(&host, query("nginx")).unwrap();
    let before_ext_switch = host.commands.lock().expect("commands").len();
    let dev_cfg = sample_kubeconfig().replace("current-context: prod", "current-context: dev");
    let mut switched_host = MockHost::with_config(&dev_cfg);
    switched_host.exec_ok = true;
    switched_host.stdout_override = Some(sample_pods().to_owned());
    *switched_host.kv.lock().expect("kv") = host.kv.lock().expect("kv").clone();
    run_query(&switched_host, query("nginx")).unwrap();
    assert_eq!(switched_host.commands.lock().expect("commands").len(), 1);

    // Advance past TTL on `host` to verify expiry re-fetches.
    let now = host.now_ms.load(Ordering::Relaxed);
    host.now_ms
        .store(now + CACHE_TTL_MS + 500, Ordering::Relaxed);
    run_query(&host, query("nginx")).unwrap();
    assert_eq!(
        host.commands.lock().expect("commands").len(),
        before_ext_switch + 1
    );
}

#[test]
fn utf8_cjk_truncation_home_shortening_and_exec_validation_are_safe() {
    let cjk = "集群连接被拒绝🚀请确认本地容器引擎已启动并且证书有效";
    assert_eq!(truncate_chars(cjk, 0), "");
    assert_eq!(truncate_chars(cjk, 9), "集群连接被拒绝🚀…");
    assert_eq!(truncate_chars(cjk, cjk.chars().count()), cjk);
    for cap in 0..=24 {
        let out = truncate_chars(cjk, cap);
        assert!(out.chars().count() <= cap);
    }
    assert_eq!(
        shorten_with_home("/workspace/dev/.kube/config", Some("/workspace/dev")),
        "~/.kube/config"
    );
    assert_eq!(
        shorten_with_home(
            r"C:\Accounts\alice\.kube\config",
            Some(r"C:\Accounts\alice")
        ),
        "~/.kube/config"
    );

    assert!(validate_exec_request("-kubectl", &[]).is_err());
    assert!(validate_exec_request("/usr/local/bin/kubectl", &[]).is_err());
    assert!(validate_exec_request("sh", &[]).is_err());
    assert!(validate_exec_request("kubectl", &["".to_owned()]).is_err());
    assert!(validate_exec_request("kubectl", &["get\0".to_owned()]).is_err());
}
