use spark_plugin_guest::{ActionKind, ItemAction, ResultItem, Scorer, item_action};

use crate::parse::{SshHost, is_valid_alias};

pub(crate) const MISSING_HOSTS_TITLE: &str = "No SSH hosts found in ~/.ssh/config";
const PLUGIN_ID: &str = "ssh-connect";

pub(crate) fn matches_global_query(query: &str) -> bool {
    let normalized = query.trim();
    normalized.eq_ignore_ascii_case("ssh") || matches!(normalized, "连接服务器" | "远程连接")
}

pub(crate) fn query_terms(trigger: Option<&str>, terms: &str, raw_query: &str) -> String {
    let text = search_text(trigger, terms, raw_query);
    if trigger_set(trigger).is_none() && matches_global_query(text) {
        String::new()
    } else {
        text.to_owned()
    }
}

fn trigger_set(trigger: Option<&str>) -> Option<&str> {
    trigger.map(str::trim).filter(|value| !value.is_empty())
}

fn search_text<'a>(trigger: Option<&str>, terms: &'a str, raw_query: &'a str) -> &'a str {
    if trigger_set(trigger).is_some() {
        terms.trim()
    } else {
        let terms = terms.trim();
        if terms.is_empty() {
            raw_query.trim()
        } else {
            terms
        }
    }
}

pub(crate) fn effective_limit(limit: u32) -> usize {
    if limit == 0 { 50 } else { limit as usize }
}

pub(crate) fn items_for_loaded(hosts: Vec<SshHost>, query: &str, limit: u32) -> Vec<ResultItem> {
    let hosts: Vec<SshHost> = hosts
        .into_iter()
        .filter(|host| is_valid_alias(&host.alias))
        .collect();
    if hosts.is_empty() {
        return vec![guide_item()];
    }
    finalize(items_from_hosts(&hosts, query), limit)
}

pub(crate) fn items_from_hosts(hosts: &[SshHost], query: &str) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(query);
    let mut items = Vec::new();
    for host in hosts {
        if !is_valid_alias(&host.alias) {
            continue;
        }
        let hostname = effective_hostname(host);
        let Some(score) = scorer.score(&[
            host.alias.as_str(),
            hostname,
            host.user.as_str(),
            host.proxy_jump.as_str(),
        ]) else {
            continue;
        };
        items.push(host_item(host, score));
    }
    items
}

fn finalize(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| {
                left.title
                    .bytes()
                    .map(|b| b.to_ascii_lowercase())
                    .cmp(right.title.bytes().map(|b| b.to_ascii_lowercase()))
            })
            .then_with(|| left.id.cmp(&right.id))
    });
    items.truncate(effective_limit(limit));
    items
}

fn guide_item() -> ResultItem {
    ResultItem {
        id: format!("{PLUGIN_ID}:guide"),
        title: MISSING_HOSTS_TITLE.to_owned(),
        subtitle: "Add a Host entry, then search again".to_owned(),
        icon_key: "terminal".to_owned(),
        badge: Some("SSH".to_owned()),
        path: None,
        preview_text: Some(
            "Create `~/.ssh/config` with a concrete host:\n\n\
             ```sshconfig\n\
             Host prod-api\n\
                 HostName 10.0.1.5\n\
                 User ubuntu\n\
             ```\n"
                .to_owned(),
        ),
        autocomplete: None,
        score: 1,
        primary_action: item_action(
            "copy-guide",
            "Copy",
            "↩",
            ActionKind::CopyText,
            MISSING_HOSTS_TITLE,
        ),
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub(crate) fn host_item(host: &SshHost, score: i64) -> ResultItem {
    let alias = host.alias.clone();
    let hostname = effective_hostname(host).to_owned();
    ResultItem {
        id: format!("{PLUGIN_ID}:{alias}"),
        title: alias.clone(),
        subtitle: host_subtitle(host),
        icon_key: "terminal".to_owned(),
        badge: Some(host_badge(host)),
        path: None,
        preview_text: Some(host_preview(host)),
        autocomplete: None,
        score,
        primary_action: connect_action(&alias),
        secondary_actions: vec![
            copy_named("copy-ssh", "Copy ssh Command", "⌘C", format!("ssh {alias}")),
            copy_named("copy-hostname", "Copy HostName", "⌘⇧C", hostname),
            copy_named(
                "copy-scp",
                "Copy scp Template",
                "⌘⌥C",
                format!("scp ./file {alias}:~/"),
            ),
        ],
        control: None,
    }
}

fn connect_action(alias: &str) -> ItemAction {
    item_action("connect", "Connect", "↩", ActionKind::PluginExecute, alias)
}

fn copy_named(id: &str, label: &str, shortcut: &str, text: String) -> ItemAction {
    item_action(id, label, shortcut, ActionKind::CopyText, text)
}

fn effective_hostname(host: &SshHost) -> &str {
    if host.hostname.is_empty() {
        host.alias.as_str()
    } else {
        host.hostname.as_str()
    }
}

fn host_subtitle(host: &SshHost) -> String {
    let hostname = effective_hostname(host);
    let mut text = if host.user.is_empty() {
        hostname.to_owned()
    } else {
        format!("{}@{hostname}", host.user)
    };
    if let Some(port) = host.port.filter(|port| *port != 22) {
        text.push(':');
        text.push_str(&port.to_string());
    }
    if let Some(jump) = proxy_label(host) {
        text.push_str(" via ");
        text.push_str(jump);
    }
    text
}

fn host_badge(host: &SshHost) -> String {
    let hostname = effective_hostname(host);
    if hostname == host.alias {
        "SSH".to_owned()
    } else {
        hostname.to_owned()
    }
}

fn proxy_label(host: &SshHost) -> Option<&str> {
    let jump = host.proxy_jump.trim();
    if jump.is_empty() || jump.eq_ignore_ascii_case("none") {
        None
    } else {
        Some(jump)
    }
}

fn host_preview(host: &SshHost) -> String {
    let alias = &host.alias;
    let hostname = if host.hostname.is_empty() {
        host.alias.as_str()
    } else {
        host.hostname.as_str()
    };
    let user = dash_if_empty(&host.user);
    let identity = dash_if_empty(&host.identity_file);
    let jump = dash_if_empty(proxy_label(host).unwrap_or(""));
    let port = host.port.unwrap_or(22);
    format!(
        "**Alias:** {alias}\n\
         **HostName:** {hostname}\n\
         **User:** {user}\n\
         **Port:** {port}\n\
         **IdentityFile:** {identity}\n\
         **ProxyJump:** {jump}\n\
         \n\
         ```sh\n\
         ssh {alias}\n\
         ```"
    )
}

fn dash_if_empty(value: &str) -> &str {
    if value.is_empty() { "—" } else { value }
}
