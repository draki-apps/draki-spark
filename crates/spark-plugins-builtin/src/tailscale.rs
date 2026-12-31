//! Tailscale peer search via `tailscale status --json`.

use std::path::PathBuf;

use spark_core::{ItemAction, ItemKind, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "tailscale",
    name: "Tailscale",
    description: "Search Tailscale peers and copy tailnet addresses",
    trigger: "ts",
    icon_key: "network",
    accent_hex: "#4C7BF4",
    category: "Network",
    placeholder: "Search tailnet peers",
    debounce_ms: 80,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Peer {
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
pub(crate) enum TailscaleSnapshot {
    Ready(Vec<Peer>),
    Hint { title: String, subtitle: String },
}

#[derive(Clone, Default)]
pub(crate) struct TailscalePlugin;

impl TailscalePlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let Some(binary) = find_tailscale() else {
            return vec![hint_item(
                "Tailscale CLI not found — install Tailscale and sign in",
                "Install Tailscale, then run tailscale up",
            )];
        };
        let output = match util::run_command(
            &ShellCommand::new(&binary, ["status", "--json"]),
            cancel,
        )
        .await
        {
            Ok(output) => output,
            Err(_) => return Vec::new(),
        };
        if cancel.is_cancelled() {
            return Vec::new();
        }
        if !output.ok {
            let detail = util::truncate_chars(output.stderr.trim(), 160);
            return vec![hint_item(
                "Tailscale is not running — open Tailscale or run tailscale up",
                &detail,
            )];
        }
        match parse_tailscale_status(&output.stdout) {
            TailscaleSnapshot::Hint { title, subtitle } => vec![hint_item(&title, &subtitle)],
            TailscaleSnapshot::Ready(peers) => items_from_peers(&peers, util::search_text(ctx)),
        }
    }
}

impl BuiltinPlugin for TailscalePlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        _payload: &'a str,
        _cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = anyhow::Result<spark_core::PluginActionOutcome>>
                + Send
                + 'a,
        >,
    > {
        let action_id = action_id.to_owned();
        util::box_future(async move { anyhow::bail!("unsupported tailscale action `{action_id}`") })
    }
}

fn find_tailscale() -> Option<PathBuf> {
    util::find_executable(
        &["tailscale"],
        &[
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
            PathBuf::from("/Applications/Tailscale.app/Contents/MacOS"),
        ],
        &[
            PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale"),
            PathBuf::from("/opt/homebrew/bin/tailscale"),
        ],
    )
}

pub(crate) fn parse_tailscale_status(text: &str) -> TailscaleSnapshot {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return TailscaleSnapshot::Hint {
            title: "Tailscale status could not be read".to_owned(),
            subtitle: "Expected JSON from tailscale status --json".to_owned(),
        };
    };
    let state = value
        .get("BackendState")
        .and_then(|state| state.as_str())
        .unwrap_or("");
    if state == "NeedsLogin" {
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
    if let Some(map) = value.get("Peer").and_then(|peer| peer.as_object()) {
        for peer in map.values() {
            if let Some(peer) = parse_peer(peer, false) {
                peers.push(peer);
            }
        }
    }
    peers.sort_by(|left, right| {
        right.this_device.cmp(&left.this_device).then_with(|| {
            left.hostname
                .to_ascii_lowercase()
                .cmp(&right.hostname.to_ascii_lowercase())
        })
    });
    TailscaleSnapshot::Ready(peers)
}

fn parse_peer(value: &serde_json::Value, this_device: bool) -> Option<Peer> {
    let dns_name = strip_dot(
        value
            .get("DNSName")
            .and_then(|name| name.as_str())
            .unwrap_or(""),
    );
    let hostname = value
        .get("HostName")
        .and_then(|name| name.as_str())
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
    let os_name = value
        .get("OS")
        .and_then(|name| name.as_str())
        .unwrap_or("")
        .to_owned();
    let mut ipv4 = String::new();
    let mut ipv6 = String::new();
    if let Some(addresses) = value.get("TailscaleIPs").and_then(|ips| ips.as_array()) {
        for address in addresses {
            let Some(address) = address.as_str() else {
                continue;
            };
            if ipv4.is_empty() && address.contains('.') && !address.contains(':') {
                ipv4 = address.to_owned();
            } else if ipv6.is_empty() && address.contains(':') {
                ipv6 = address.to_owned();
            }
        }
    }
    let online = value
        .get("Online")
        .and_then(|online| online.as_bool())
        .unwrap_or(this_device);
    let exit_node = value
        .get("ExitNode")
        .and_then(|flag| flag.as_bool())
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

pub(crate) fn peer_subtitle(peer: &Peer) -> String {
    let mark = if peer.online {
        "● Online"
    } else {
        "○ Offline"
    };
    let address = if peer.ipv4.is_empty() {
        peer.ipv6.as_str()
    } else {
        peer.ipv4.as_str()
    };
    let mut subtitle = if address.is_empty() {
        mark.to_owned()
    } else {
        format!("{mark} · {address}")
    };
    if !peer.os.is_empty() {
        subtitle.push_str(" · ");
        subtitle.push_str(&peer.os);
    }
    if peer.exit_node {
        subtitle.push_str(" · Exit Node");
    }
    if peer.this_device {
        subtitle.push_str(" · This device");
    }
    subtitle
}

pub(crate) fn items_from_peers(peers: &[Peer], query: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for peer in peers {
        let Some(score) = scorer.score(&[
            peer.hostname.as_str(),
            peer.dns_name.as_str(),
            peer.ipv4.as_str(),
            peer.ipv6.as_str(),
            peer.os.as_str(),
        ]) else {
            continue;
        };
        let mut secondary = Vec::new();
        if !peer.dns_name.is_empty() {
            secondary.push(util::named(
                "copy-dns",
                "Copy MagicDNS",
                "⌘D",
                ItemAction::CopyText {
                    text: peer.dns_name.clone(),
                },
            ));
        }
        if !peer.ipv6.is_empty() {
            secondary.push(util::named(
                "copy-ipv6",
                "Copy IPv6",
                "⌘6",
                ItemAction::CopyText {
                    text: peer.ipv6.clone(),
                },
            ));
        }
        if !peer.dns_name.is_empty() {
            secondary.push(util::named(
                "open-https",
                "Open HTTPS",
                "⌘O",
                ItemAction::OpenUrl {
                    url: format!("https://{}", peer.dns_name),
                },
            ));
        }
        let copy_text = if peer.ipv4.is_empty() {
            peer.ipv6.clone()
        } else {
            peer.ipv4.clone()
        };
        items.push(util::draft_item(ItemDraft {
            id: format!("tailscale:{}:{}", peer.hostname, copy_text),
            title: peer.hostname.clone(),
            subtitle: peer_subtitle(peer),
            kind: ItemKind::Plugin,
            icon_key: "network".to_owned(),
            path: None,
            preview_text: None,
            badge: if peer.ipv4.is_empty() {
                None
            } else {
                Some(peer.ipv4.clone())
            },
            score,
            primary: ItemAction::CopyText { text: copy_text },
            secondary,
        }));
    }
    items
}

fn hint_item(title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: format!("tailscale:hint:{title}"),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "network".to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Tailscale".to_owned()),
        score: 1_000,
        primary: ItemAction::CopyText {
            text: "tailscale up".to_owned(),
        },
        secondary: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_self_online_offline_and_exit_node() {
        let json = r#"{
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
                "nodekey:work": {
                    "HostName": "work",
                    "DNSName": "work.tailnet.ts.net.",
                    "OS": "windows",
                    "TailscaleIPs": ["100.9.8.7"],
                    "Online": true
                }
            }
        }"#;
        let TailscaleSnapshot::Ready(peers) = parse_tailscale_status(json) else {
            panic!("expected peers");
        };
        assert_eq!(peers.len(), 3);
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
        let items = items_from_peers(&peers, "box");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].badge.as_deref(), Some("100.4.5.6"));
        assert!(
            matches!(items[0].primary_action, ItemAction::CopyText { ref text } if text == "100.4.5.6")
        );
        assert!(
            items[0]
                .secondary_actions
                .iter()
                .any(|action| action.label == "Copy MagicDNS")
        );
        assert!(items[0].secondary_actions.iter().any(|action| {
            matches!(action.action, ItemAction::OpenUrl { ref url } if url == "https://box.tailnet.ts.net")
        }));

        let needs_login = parse_tailscale_status(r#"{"BackendState":"NeedsLogin"}"#);
        assert!(
            matches!(needs_login, TailscaleSnapshot::Hint { ref title, .. } if title.contains("tailscale up"))
        );
    }
}
