use spark_plugin_guest::{ActionKind, ResultItem, Scorer, item_action};

use crate::parse::{Peer, safe_dns};

pub fn peer_subtitle(peer: &Peer) -> String {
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

pub fn items_from_peers(peers: &[Peer], query: &str, limit: usize) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(query);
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
        if safe_dns(&peer.dns_name) {
            secondary.push(item_action(
                "copy-dns",
                "Copy MagicDNS",
                "⌘D",
                ActionKind::CopyText,
                peer.dns_name.clone(),
            ));
            secondary.push(item_action(
                "open-https",
                "Open HTTPS",
                "⌘O",
                ActionKind::OpenUrl,
                format!("https://{}", peer.dns_name),
            ));
        }
        if !peer.ipv6.is_empty() {
            secondary.push(item_action(
                "copy-ipv6",
                "Copy IPv6",
                "⌘6",
                ActionKind::CopyText,
                peer.ipv6.clone(),
            ));
        }
        let copy_text = if peer.ipv4.is_empty() {
            peer.ipv6.clone()
        } else {
            peer.ipv4.clone()
        };
        if copy_text.is_empty() {
            continue;
        }
        items.push(ResultItem {
            id: format!("tailscale:{}:{copy_text}", peer.hostname),
            title: peer.hostname.clone(),
            subtitle: peer_subtitle(peer),
            icon_key: "network".to_owned(),
            badge: if peer.ipv4.is_empty() {
                None
            } else {
                Some(peer.ipv4.clone())
            },
            path: None,
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: item_action("copy-ip", "Copy IP", "↩", ActionKind::CopyText, copy_text),
            secondary_actions: secondary,
            control: None,
        });
        if items.len() >= limit {
            break;
        }
    }
    items
}

pub fn hint_item(title: &str, subtitle: &str) -> ResultItem {
    ResultItem {
        id: format!("tailscale:hint:{title}"),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        icon_key: "network".to_owned(),
        badge: Some("Tailscale".to_owned()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1_000,
        primary_action: item_action(
            "copy-up",
            "Copy",
            "↩",
            ActionKind::CopyText,
            "tailscale up".to_owned(),
        ),
        secondary_actions: Vec::new(),
        control: None,
    }
}
