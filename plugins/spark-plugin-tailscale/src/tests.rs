use spark_plugin_guest::{ActionKind, ExecRequest, ExecResponse, HostApi, QueryInput};

use super::items::peer_subtitle;
use super::parse::{TailscaleSnapshot, parse_tailscale_status, safe_dns};
use super::query_with;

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
    calls: std::cell::RefCell<Vec<(String, Vec<String>)>>,
    canceled: bool,
}

impl HostApi for Mock {
    fn is_canceled(&self) -> bool {
        self.canceled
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
fn parses_self_filters_and_rejects_unsafe_names() {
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
    let evil = peers.iter().find(|peer| peer.hostname == "bad;rm").unwrap();
    assert!(
        evil.ipv4.is_empty(),
        "metacharacters are not treated as addresses"
    );
    assert!(!safe_dns(&evil.dns_name));
    assert!(!safe_dns("bad host.ts.net"));
    assert!(!safe_dns("-evil.ts.net"));

    let needs = parse_tailscale_status(r#"{"BackendState":"NeedsLogin"}"#);
    assert!(
        matches!(needs, TailscaleSnapshot::Hint { ref title, .. } if title.contains("tailscale up"))
    );
}

#[test]
fn query_runs_status_json_and_copies_addresses() {
    let host = Mock {
        response: Ok(ExecResponse {
            exit_code: 0,
            stdout: JSON.as_bytes().to_vec(),
            stderr: Vec::new(),
        }),
        calls: std::cell::RefCell::new(Vec::new()),
        canceled: false,
    };
    let items = query_with(&host, input("box")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].badge.as_deref(), Some("100.4.5.6"));
    assert_eq!(items[0].primary_action.kind, ActionKind::CopyText);
    assert_eq!(items[0].primary_action.target, "100.4.5.6");
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .any(|action| action.label == "Copy MagicDNS")
    );
    assert!(items[0].secondary_actions.iter().any(|action| {
        action.kind == ActionKind::OpenUrl && action.target == "https://box.tailnet.ts.net"
    }));
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .all(|action| !action.target.contains(';'))
    );
    let calls = host.calls.borrow();
    assert_eq!(calls[0].0, "tailscale");
    assert_eq!(calls[0].1, vec!["status".to_owned(), "--json".to_owned()]);
}

#[test]
fn missing_cli_and_cancel() {
    let host = Mock {
        response: Err("tailscale: no such file or directory".to_owned()),
        calls: std::cell::RefCell::new(Vec::new()),
        canceled: false,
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
            stderr: b"stopped".to_vec(),
        }),
        calls: std::cell::RefCell::new(Vec::new()),
        canceled: false,
    };
    assert!(
        query_with(&host, input("")).unwrap()[0]
            .title
            .contains("not running")
    );
    let host = Mock {
        response: Err("nope".to_owned()),
        calls: std::cell::RefCell::new(Vec::new()),
        canceled: true,
    };
    assert!(query_with(&host, input("box")).unwrap().is_empty());
}
