use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use spark_plugin_guest::{ActionKind, ExecRequest, ExecResponse, HostApi, QueryInput};

use super::cache::CACHE_TTL_MS;
use super::items::{items_from_peers, peer_subtitle};
use super::parse::{Peer, TailscaleSnapshot, parse_tailscale_status, safe_dns};
use super::{execute_with, query_with, truncate_chars, validate_exec};

const JSON: &str = r#"{
    "BackendState": "Running",
    "Self": {
        "HostName": "mbp",
        "DNSName": "mbp.tailnet.ts.net.",
        "OS": "macOS",
        "TailscaleIPs": ["100.1.2.3", "fd7a:115c:a1e0::1"],
        "Online": true,
        "ExitNode": false
    },
    "Peer": {
        "nodekey:box": {
            "HostName": "box",
            "DNSName": "box.tailnet.ts.net.",
            "OS": "linux",
            "TailscaleIPs": ["100.4.5.6", "fd7a:115c:a1e0::2"],
            "Online": false,
            "ExitNode": true
        },
        "nodekey:cjk": {
            "HostName": "开发机🚀",
            "DNSName": "dev-box.tailnet.ts.net.",
            "OS": "linux",
            "TailscaleIPs": ["100.7.8.9"],
            "Online": true,
            "ExitNode": false
        },
        "nodekey:evil": {
            "HostName": "bad;rm",
            "DNSName": "bad host.ts.net",
            "OS": "linux",
            "TailscaleIPs": ["100.9.9.9;id", "not an ip"],
            "Online": true
        }
    }
}"#;

struct Mock {
    response: Result<ExecResponse, String>,
    calls: RefCell<Vec<(String, Vec<String>)>>,
    canceled: bool,
    now_ms: Cell<u64>,
    kv: RefCell<HashMap<String, String>>,
}

impl Mock {
    fn ok(stdout: &str) -> Self {
        Self {
            response: Ok(ExecResponse {
                exit_code: 0,
                stdout: stdout.as_bytes().to_vec(),
                stderr: Vec::new(),
            }),
            calls: RefCell::new(Vec::new()),
            canceled: false,
            now_ms: Cell::new(1_000),
            kv: RefCell::new(HashMap::new()),
        }
    }
}

impl HostApi for Mock {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn now_unix_ms(&self) -> u64 {
        self.now_ms.get()
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.borrow().get(key).cloned()
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        self.kv
            .borrow_mut()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.calls
            .borrow_mut()
            .push((req.program.clone(), req.args.clone()));
        self.response.clone()
    }
}

fn input(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: format!("ts {terms}"),
        trigger: Some("ts".to_owned()),
        terms: terms.to_owned(),
        limit: 20,
    }
}

#[test]
fn parses_self_cjk_peers_filters_and_rejects_unsafe_names() {
    let TailscaleSnapshot::Ready(peers) = parse_tailscale_status(JSON) else {
        panic!("expected peers");
    };
    assert!(peers[0].this_device);
    assert_eq!(peers[0].hostname, "mbp");
    assert_eq!(peers[0].dns_name, "mbp.tailnet.ts.net");
    assert_eq!(
        peer_subtitle(&peers[0]),
        "● Online · 100.1.2.3 · macOS · This device"
    );
    let box_peer = peers.iter().find(|peer| peer.hostname == "box").unwrap();
    assert_eq!(
        peer_subtitle(box_peer),
        "○ Offline · 100.4.5.6 · linux · Exit Node"
    );
    let cjk_peer = peers
        .iter()
        .find(|peer| peer.hostname == "开发机🚀")
        .unwrap();
    assert_eq!(cjk_peer.ipv4, "100.7.8.9");
    let evil = peers.iter().find(|peer| peer.hostname == "bad;rm").unwrap();
    assert!(
        evil.ipv4.is_empty(),
        "metacharacters are not treated as addresses"
    );
    assert!(!safe_dns(&evil.dns_name));
    assert!(!safe_dns("bad host.ts.net"));
    assert!(!safe_dns("-evil.ts.net"));
    assert!(!safe_dns(".leading.dot"));
    assert!(!safe_dns("double..dot.ts.net"));

    let needs = parse_tailscale_status(r#"{"BackendState":"NeedsLogin"}"#);
    assert!(
        matches!(needs, TailscaleSnapshot::Hint { ref title, .. } if title.contains("tailscale up"))
    );
}

#[test]
fn query_runs_status_json_caches_in_kv_and_invalidates_on_refresh() {
    let host = Mock::ok(JSON);
    let items = query_with(&host, input("box")).unwrap();
    assert!(items.iter().any(|item| item.title == "box"));
    let box_item = items.iter().find(|item| item.title == "box").unwrap();
    assert_eq!(box_item.badge.as_deref(), Some("100.4.5.6"));
    assert_eq!(box_item.primary_action.kind, ActionKind::CopyText);
    assert_eq!(box_item.primary_action.target, "100.4.5.6");
    assert!(
        box_item
            .secondary_actions
            .iter()
            .any(|action| action.label == "Copy MagicDNS")
    );
    assert!(box_item.secondary_actions.iter().any(|action| {
        action.kind == ActionKind::OpenUrl && action.target == "https://box.tailnet.ts.net"
    }));
    assert!(
        box_item
            .secondary_actions
            .iter()
            .any(|action| action.id == "refresh")
    );
    assert_eq!(host.calls.borrow().len(), 1);
    assert_eq!(
        host.calls.borrow()[0],
        (
            "tailscale".to_owned(),
            vec!["status".to_owned(), "--json".to_owned()]
        )
    );

    // Next keystroke hits KV cache without re-running `tailscale status --json`.
    host.now_ms.set(1_000 + CACHE_TTL_MS / 2);
    let cjk_items = query_with(&host, input("开发机")).unwrap();
    assert_eq!(cjk_items.len(), 1);
    assert_eq!(cjk_items[0].title, "开发机🚀");
    assert_eq!(host.calls.borrow().len(), 1);

    // Explicit `refresh` action invalidates cache and refreshes results.
    let outcome = execute_with(&host, "refresh", "").unwrap();
    assert!(outcome.refresh_results);
    assert!(!outcome.close_launcher);

    query_with(&host, input("mbp")).unwrap();
    assert_eq!(host.calls.borrow().len(), 2);

    // TTL expiration triggers a live CLI refresh.
    host.now_ms.set(host.now_ms.get() + CACHE_TTL_MS + 100);
    query_with(&host, input("mbp")).unwrap();
    assert_eq!(host.calls.borrow().len(), 3);
}

#[test]
fn sorts_by_relevance_before_truncating_limit_and_handles_utf8() {
    let peers = vec![
        Peer {
            hostname: "alpha-api-proxy".to_owned(),
            dns_name: "alpha-api-proxy.ts.net".to_owned(),
            os: "linux".to_owned(),
            ipv4: "100.0.0.1".to_owned(),
            ipv6: String::new(),
            online: false,
            exit_node: false,
            this_device: false,
        },
        Peer {
            hostname: "api".to_owned(),
            dns_name: "api.ts.net".to_owned(),
            os: "linux".to_owned(),
            ipv4: "100.0.0.2".to_owned(),
            ipv6: String::new(),
            online: true,
            exit_node: false,
            this_device: false,
        },
    ];
    let top = items_from_peers(&peers, "api", 1);
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].title, "api");

    let cjk_err = "守护进程未启动🚀请先打开客户端并登录网络节点状态检查失败";
    assert_eq!(truncate_chars(cjk_err, 0), "");
    assert_eq!(truncate_chars(cjk_err, 9), "守护进程未启动🚀…");
    assert_eq!(truncate_chars(cjk_err, cjk_err.chars().count()), cjk_err);
    for cap in 0..=20 {
        let out = truncate_chars(cjk_err, cap);
        assert!(out.chars().count() <= cap);
    }

    let valid_ip_bad_dns = Peer {
        hostname: "nas".to_owned(),
        dns_name: "bad host.ts.net".to_owned(),
        os: "linux".to_owned(),
        ipv4: "100.9.9.9".to_owned(),
        ipv6: String::new(),
        online: true,
        exit_node: false,
        this_device: false,
    };
    let rendered = items_from_peers(&[valid_ip_bad_dns], "", 10);
    assert_eq!(rendered.len(), 1);
    assert!(
        rendered[0]
            .secondary_actions
            .iter()
            .all(|a| a.id != "copy-dns" && a.id != "open-https")
    );
    assert!(validate_exec("-tailscale", &[]).is_err());
    assert!(validate_exec("sh", &[]).is_err());
    assert!(validate_exec("tailscale", &["status\0".to_owned()]).is_err());
}

#[test]
fn missing_cli_daemon_stopped_and_cancel() {
    let host = Mock {
        response: Err("tailscale: no such file or directory".to_owned()),
        ..Mock::ok("")
    };
    assert!(
        query_with(&host, input("")).unwrap()[0]
            .title
            .contains("not found")
    );
    let host = Mock {
        response: Ok(ExecResponse {
            exit_code: 1,
            stdout: Vec::new(),
            stderr: "节点连接失败🚀守护进程已停止".as_bytes().to_vec(),
        }),
        ..Mock::ok("")
    };
    let stopped = &query_with(&host, input("")).unwrap()[0];
    assert!(stopped.title.contains("not running"));
    assert!(stopped.subtitle.contains("守护进程已停止"));

    let host = Mock {
        response: Err("nope".to_owned()),
        canceled: true,
        ..Mock::ok("")
    };
    assert!(query_with(&host, input("box")).unwrap().is_empty());
    assert_eq!(execute_with(&host, "refresh", "").unwrap_err(), "cancelled");
    assert!(
        execute_with(&Mock::ok(JSON), "unknown", "")
            .unwrap_err()
            .contains("unsupported tailscale action")
    );
}
