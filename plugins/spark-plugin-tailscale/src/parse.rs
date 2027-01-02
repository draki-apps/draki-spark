use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peer {
    pub hostname: String,
    pub dns_name: String,
    pub os: String,
    pub ipv4: String,
    pub ipv6: String,
    pub online: bool,
    pub exit_node: bool,
    pub this_device: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TailscaleSnapshot {
    Ready(Vec<Peer>),
    Hint { title: String, subtitle: String },
}

pub fn parse_tailscale_status(text: &str) -> TailscaleSnapshot {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return TailscaleSnapshot::Hint {
            title: "Tailscale status could not be read".to_owned(),
            subtitle: "Expected JSON from tailscale status --json".to_owned(),
        };
    };
    let state = value
        .get("BackendState")
        .and_then(Value::as_str)
        .unwrap_or("");
    if state == "NeedsLogin" || state == "NeedsMachineAuth" {
        return TailscaleSnapshot::Hint {
            title: "Tailscale needs login — run tailscale up".to_owned(),
            subtitle: "Sign in to your tailnet to list peers".to_owned(),
        };
    }
    if state != "Running" {
        return TailscaleSnapshot::Hint {
            title: "Tailscale is not running — open Tailscale or run tailscale up".to_owned(),
            subtitle: if state.is_empty() {
                "The Tailscale daemon did not report Running".to_owned()
            } else {
                format!("Backend state is {state}")
            },
        };
    }
    let mut peers = Vec::new();
    if let Some(itself) = value.get("Self")
        && let Some(peer) = parse_peer(itself, true)
    {
        peers.push(peer);
    }
    if let Some(map) = value.get("Peer").and_then(Value::as_object) {
        for peer in map.values() {
            if let Some(peer) = parse_peer(peer, false) {
                peers.push(peer);
            }
        }
    }
    peers.sort_by(|left, right| {
        right
            .this_device
            .cmp(&left.this_device)
            .then_with(|| cmp_ascii_icase(&left.hostname, &right.hostname))
    });
    TailscaleSnapshot::Ready(peers)
}

fn parse_peer(value: &Value, this_device: bool) -> Option<Peer> {
    let dns_name = strip_dot(value.get("DNSName").and_then(Value::as_str).unwrap_or(""));
    let hostname = value
        .get("HostName")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            dns_name
                .split('.')
                .next()
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "unknown".to_owned());
    if !is_display_safe(&hostname) || !is_display_safe(&dns_name) {
        return None;
    }
    let os_name = value
        .get("OS")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if !is_display_safe(&os_name) {
        return None;
    }
    let mut ipv4 = String::new();
    let mut ipv6 = String::new();
    if let Some(addresses) = value.get("TailscaleIPs").and_then(Value::as_array) {
        for address in addresses {
            let Some(address) = address.as_str() else {
                continue;
            };
            if !is_ip_token(address) {
                continue;
            }
            if ipv4.is_empty() && address.contains('.') && !address.contains(':') {
                ipv4 = address.to_owned();
            } else if ipv6.is_empty() && address.contains(':') {
                ipv6 = address.to_owned();
            }
        }
    }
    let online = value
        .get("Online")
        .and_then(Value::as_bool)
        .unwrap_or(this_device);
    let exit_node = value
        .get("ExitNode")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(Peer {
        hostname,
        dns_name,
        os: os_name,
        ipv4,
        ipv6,
        online,
        exit_node,
        this_device,
    })
}

fn strip_dot(name: &str) -> String {
    name.trim_end_matches('.').to_owned()
}

fn is_display_safe(value: &str) -> bool {
    !value
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
}

fn is_ip_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() || matches!(ch, '.' | ':'))
}

pub fn safe_dns(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 253
        && !name.starts_with('-')
        && !name.starts_with('.')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
        && !name.contains("..")
}

fn cmp_ascii_icase(left: &str, right: &str) -> std::cmp::Ordering {
    left.bytes()
        .map(|b| b.to_ascii_lowercase())
        .cmp(right.bytes().map(|b| b.to_ascii_lowercase()))
}
