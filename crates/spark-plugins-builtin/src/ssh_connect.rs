//! Search `~/.ssh/config` hosts and connect with `ssh <alias>` in a terminal.

#![cfg_attr(not(test), allow(dead_code))]

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, HostOs, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "ssh-connect",
    name: "SSH Connect",
    description: "Search ~/.ssh/config hosts and connect in terminal",
    trigger: "ssh",
    icon_key: "terminal",
    accent_hex: "#14B8A6",
    category: "Developer",
    placeholder: "Search SSH hosts by alias, IP, or user",
    debounce_ms: 0,
};

/// Root config is depth 0. Included files are parsed through this depth and no further.
const MAX_INCLUDE_DEPTH: usize = 4;
const MAX_CONFIG_FILES: usize = 256;
const MISSING_HOSTS_TITLE: &str = "No SSH hosts found in ~/.ssh/config";

#[derive(Clone, Default)]
pub(crate) struct SshConnectPlugin {
    config_override: Option<PathBuf>,
}

impl SshConnectPlugin {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    fn with_config(path: PathBuf) -> Self {
        Self {
            config_override: Some(path),
        }
    }

    pub(crate) fn matches_global_query(query: &str) -> bool {
        let normalized = query.trim();
        normalized.eq_ignore_ascii_case("ssh") || matches!(normalized, "连接服务器" | "远程连接")
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let path = self.config_path();
        let terms = query_terms(ctx).to_owned();
        let limit = ctx.limit;
        let Some(hosts) = util::blocking(cancel, move || parse_ssh_config_file(&path)).await else {
            return Vec::new();
        };
        if cancel.is_cancelled() {
            return Vec::new();
        }
        items_for_loaded(hosts, &terms, limit)
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if action_id != "connect" {
            anyhow::bail!("unsupported ssh action `{action_id}`");
        }
        let alias = payload.trim();
        if !is_valid_alias(alias) {
            anyhow::bail!("invalid ssh alias");
        }
        let command = connect_command(alias, detect_target());
        util::spawn_detached(&command, cancel).await?;
        Ok(connecting_outcome(alias))
    }

    fn config_path(&self) -> PathBuf {
        self.config_override
            .clone()
            .unwrap_or_else(default_ssh_config_path)
    }
}

impl BuiltinPlugin for SshConnectPlugin {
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
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

pub fn matches_global_query(query: &str) -> bool {
    SshConnectPlugin::matches_global_query(query)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SshHost {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: Option<u16>,
    pub identity_file: String,
    pub proxy_jump: String,
}

/// Reads an OpenSSH client config. Missing files yield an empty list.
///
/// `Include` paths are absolute, `~/...`, or relative to the root file's directory
/// (normally `~/.ssh/`). Globs are expanded without a shell. Cycles and nests deeper
/// than [`MAX_INCLUDE_DEPTH`] are skipped.
pub(crate) fn parse_ssh_config_file(path: &Path) -> Vec<SshHost> {
    let ssh_dir = config_directory(path);
    let mut acc = Acc::default();
    parse_file(path, &ssh_dir, 0, &mut acc);
    acc.finish()
}

pub(crate) fn is_valid_alias(alias: &str) -> bool {
    let mut chars = alias.chars();
    match chars.next() {
        Some(first) if first != '-' && is_alias_char(first) => chars.all(is_alias_char),
        _ => false,
    }
}

fn is_alias_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-')
}

fn query_terms(ctx: &QueryContext) -> &str {
    let text = util::search_text(ctx);
    if util::normalized_trigger(ctx).is_none() && matches_global_query(text) {
        ""
    } else {
        text
    }
}

fn default_ssh_config_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".ssh")
        .join("config")
}

fn config_directory(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

#[derive(Debug, Clone, Default)]
struct HostSettings {
    hostname: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_file: Option<String>,
    proxy_jump: Option<String>,
    proxy_cleared: bool,
}

impl HostSettings {
    fn fill_from(&mut self, other: &HostSettings) {
        if self.hostname.is_none() {
            self.hostname = other.hostname.clone();
        }
        if self.user.is_none() {
            self.user = other.user.clone();
        }
        if self.port.is_none() {
            self.port = other.port;
        }
        if self.identity_file.is_none() {
            self.identity_file = other.identity_file.clone();
        }
        if self.proxy_jump.is_none() && !self.proxy_cleared {
            if other.proxy_cleared {
                self.proxy_cleared = true;
            } else {
                self.proxy_jump = other.proxy_jump.clone();
            }
        }
    }

    fn set_port(&mut self, value: &str) {
        if self.port.is_some() {
            return;
        }
        if let Ok(port) = value.parse::<u16>()
            && port > 0
        {
            self.port = Some(port);
        }
    }

    fn set_proxy(&mut self, value: &str) {
        if self.proxy_jump.is_some() || self.proxy_cleared {
            return;
        }
        if value.eq_ignore_ascii_case("none") {
            self.proxy_cleared = true;
        } else if !value.is_empty() {
            self.proxy_jump = Some(value.to_owned());
        }
    }
}

struct PartialHost {
    alias: String,
    settings: HostSettings,
}

impl PartialHost {
    fn into_host(self) -> SshHost {
        SshHost {
            alias: self.alias,
            hostname: self.settings.hostname.unwrap_or_default(),
            user: self.settings.user.unwrap_or_default(),
            port: self.settings.port,
            identity_file: self.settings.identity_file.unwrap_or_default(),
            proxy_jump: if self.settings.proxy_cleared {
                String::new()
            } else {
                self.settings.proxy_jump.unwrap_or_default()
            },
        }
    }
}

#[derive(Default)]
struct Acc {
    visited: HashSet<PathBuf>,
    hosts: Vec<PartialHost>,
    defaults: HostSettings,
}

impl Acc {
    fn finish(mut self) -> Vec<SshHost> {
        for host in &mut self.hosts {
            host.settings.fill_from(&self.defaults);
        }
        self.hosts.into_iter().map(PartialHost::into_host).collect()
    }
}

enum Targets {
    Prelude,
    DefaultsOnly,
    Concrete {
        aliases: Vec<String>,
        also_defaults: bool,
    },
    Ignore,
}

struct Frame {
    targets: Targets,
    settings: HostSettings,
}

impl Frame {
    fn prelude() -> Self {
        Self {
            targets: Targets::Prelude,
            settings: HostSettings::default(),
        }
    }

    fn ignore() -> Self {
        Self {
            targets: Targets::Ignore,
            settings: HostSettings::default(),
        }
    }

    fn from_patterns(args: &[String]) -> Self {
        let mut aliases = Vec::new();
        let mut star = false;
        for pattern in args {
            if pattern == "*" {
                star = true;
            } else if !is_skipped_pattern(pattern) {
                aliases.push(pattern.clone());
            }
        }
        let targets = if !aliases.is_empty() {
            Targets::Concrete {
                aliases,
                also_defaults: star,
            }
        } else if star {
            Targets::DefaultsOnly
        } else {
            Targets::Ignore
        };
        Self {
            targets,
            settings: HostSettings::default(),
        }
    }

    fn commit(&mut self, acc: &mut Acc) {
        let settings = std::mem::take(&mut self.settings);
        let targets = std::mem::replace(&mut self.targets, Targets::Ignore);
        match targets {
            Targets::Prelude | Targets::DefaultsOnly => acc.defaults.fill_from(&settings),
            Targets::Concrete {
                aliases,
                also_defaults,
            } => {
                if also_defaults {
                    acc.defaults.fill_from(&settings);
                }
                for alias in aliases {
                    upsert_host(&mut acc.hosts, &alias, &settings);
                }
            }
            Targets::Ignore => {}
        }
    }

    fn apply(&mut self, key: &str, args: &[String]) {
        if matches!(self.targets, Targets::Ignore) {
            return;
        }
        let Some(value) = args.first() else {
            return;
        };
        match key {
            "hostname" => set_string(&mut self.settings.hostname, value),
            "user" => set_string(&mut self.settings.user, value),
            "port" => self.settings.set_port(value),
            "identityfile" => set_string(&mut self.settings.identity_file, value),
            "proxyjump" => self.settings.set_proxy(value),
            _ => {}
        }
    }
}

fn is_skipped_pattern(pattern: &str) -> bool {
    pattern.starts_with('!') || pattern.contains('*') || pattern.contains('?')
}

fn set_string(slot: &mut Option<String>, value: &str) {
    if !(slot.is_none() && !value.is_empty()) {
        return;
    }
    *slot = Some(value.to_owned());
}

fn upsert_host(hosts: &mut Vec<PartialHost>, alias: &str, settings: &HostSettings) {
    if let Some(existing) = hosts.iter_mut().find(|host| host.alias == alias) {
        existing.settings.fill_from(settings);
        return;
    }
    hosts.push(PartialHost {
        alias: alias.to_owned(),
        settings: settings.clone(),
    });
}

fn parse_file(path: &Path, ssh_dir: &Path, depth: usize, acc: &mut Acc) {
    if depth > MAX_INCLUDE_DEPTH || acc.visited.len() >= MAX_CONFIG_FILES {
        return;
    }
    let Ok(canonical) = path.canonicalize() else {
        return;
    };
    if !canonical.is_file() {
        return;
    }
    if !acc.visited.insert(canonical.clone()) {
        return;
    }
    let Ok(bytes) = std::fs::read(&canonical) else {
        return;
    };
    let owned = String::from_utf8_lossy(&bytes);
    let text = owned.trim_start_matches('\u{feff}');
    let mut frame = Frame::prelude();
    for line in logical_lines(text) {
        let Some((key, args)) = tokenize_line(&line) else {
            continue;
        };
        let key = key.to_ascii_lowercase();
        match key.as_str() {
            "host" => {
                frame.commit(acc);
                frame = Frame::from_patterns(&args);
            }
            "match" => {
                frame.commit(acc);
                frame = Frame::ignore();
            }
            "include" => {
                for pattern in &args {
                    for include_path in expand_include_pattern(pattern, ssh_dir) {
                        parse_file(&include_path, ssh_dir, depth + 1, acc);
                    }
                }
            }
            _ => frame.apply(&key, &args),
        }
    }
    frame.commit(acc);
}

fn logical_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut pending = String::new();
    for raw in text.split('\n') {
        let raw = raw.trim_end_matches('\r');
        let trimmed = raw.trim_end();
        let continues = !raw.trim_start().starts_with('#')
            && trimmed.ends_with('\\')
            && !trimmed.ends_with("\\\\");
        if continues {
            let kept = trimmed[..trimmed.len() - 1].trim_end();
            if !pending.is_empty() {
                pending.push(' ');
            }
            pending.push_str(kept);
            continue;
        }
        if pending.is_empty() {
            lines.push(raw.to_owned());
        } else {
            pending.push(' ');
            pending.push_str(raw.trim());
            lines.push(std::mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        lines.push(pending);
    }
    lines
}

fn tokenize_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (key, mut rest) = read_keyword(line)?;
    if key.is_empty() {
        return None;
    }
    let mut args = Vec::new();
    while let Some((arg, next)) = read_arg(rest) {
        if !arg.is_empty() {
            args.push(arg.to_owned());
        }
        rest = next;
    }
    Some((key.to_owned(), args))
}

fn read_keyword(input: &str) -> Option<(&str, &str)> {
    let end = input
        .find(|ch: char| ch.is_whitespace() || ch == '=')
        .unwrap_or(input.len());
    if end == 0 {
        return None;
    }
    let key = &input[..end];
    let mut rest = input[end..].trim_start();
    if let Some(stripped) = rest.strip_prefix('=') {
        rest = stripped.trim_start();
    }
    Some((key, rest))
}

fn read_arg(input: &str) -> Option<(&str, &str)> {
    let input = input.trim_start();
    if input.is_empty() || input.starts_with('#') {
        return None;
    }
    let mut chars = input.chars();
    let first = chars.next()?;
    if first == '"' || first == '\'' {
        let rest = &input[first.len_utf8()..];
        if let Some(end) = rest.find(first) {
            return Some((&rest[..end], &rest[end + first.len_utf8()..]));
        }
        return Some((rest, ""));
    }
    let end = input.find(char::is_whitespace).unwrap_or(input.len());
    Some((&input[..end], &input[end..]))
}

fn expand_home(raw: &str) -> String {
    if raw == "~" {
        return dirs::home_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| raw.to_owned());
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest).to_string_lossy().into_owned();
    }
    raw.to_owned()
}

fn expand_include_pattern(raw: &str, ssh_dir: &Path) -> Vec<PathBuf> {
    let expanded = expand_home(raw.trim());
    if expanded.is_empty() {
        return Vec::new();
    }
    let full = if Path::new(&expanded).is_absolute() {
        PathBuf::from(expanded)
    } else {
        ssh_dir.join(expanded)
    };
    if !path_has_glob(&full) {
        return vec![full];
    }
    let (anchor, components) = split_glob(full);
    let mut current = vec![anchor];
    for component in components {
        let mut next = Vec::new();
        if !has_glob(&component) {
            for dir in current {
                next.push(dir.join(&component));
            }
        } else {
            for dir in current {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                let mut matched = Vec::new();
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if component_matches(&component, &name) {
                        matched.push(dir.join(name));
                    }
                }
                matched.sort();
                next.extend(matched);
            }
        }
        current = next;
        if current.is_empty() {
            break;
        }
    }
    current
}

fn path_has_glob(path: &Path) -> bool {
    path.components().any(|component| match component {
        Component::Normal(value) => has_glob(&value.to_string_lossy()),
        _ => false,
    })
}

fn split_glob(path: PathBuf) -> (PathBuf, Vec<String>) {
    let mut anchor = PathBuf::new();
    let mut rest = Vec::new();
    let mut globbing = false;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => anchor.push(prefix.as_os_str()),
            Component::RootDir => anchor.push(component.as_os_str()),
            Component::CurDir => {
                if globbing {
                    rest.push(".".to_owned());
                }
            }
            Component::ParentDir => {
                if globbing {
                    rest.push("..".to_owned());
                } else {
                    anchor.push("..");
                }
            }
            Component::Normal(value) => {
                let text = value.to_string_lossy().into_owned();
                if !globbing && !has_glob(&text) {
                    anchor.push(&text);
                } else {
                    globbing = true;
                    rest.push(text);
                }
            }
        }
    }
    if anchor.as_os_str().is_empty() {
        anchor.push(".");
    }
    (anchor, rest)
}

fn has_glob(text: &str) -> bool {
    text.contains('*') || text.contains('?')
}

fn component_matches(pattern: &str, name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    if !pattern.starts_with('.') && name.starts_with('.') {
        return false;
    }
    glob_match(pattern, name)
}

fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern = pattern.as_bytes();
    let text = text.as_bytes();
    let mut pattern_index = 0;
    let mut text_index = 0;
    let mut star_pattern = None;
    let mut star_text = 0;
    while text_index < text.len() {
        if pattern_index < pattern.len()
            && (pattern[pattern_index] == b'?' || pattern[pattern_index] == text[text_index])
        {
            pattern_index += 1;
            text_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == b'*' {
            star_pattern = Some(pattern_index);
            star_text = text_index;
            pattern_index += 1;
        } else if let Some(saved) = star_pattern {
            star_text += 1;
            text_index = star_text;
            pattern_index = saved + 1;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == b'*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

fn items_for_loaded(hosts: Vec<SshHost>, query: &str, limit: usize) -> Vec<SearchItem> {
    let hosts: Vec<SshHost> = hosts
        .into_iter()
        .filter(|host| is_valid_alias(&host.alias))
        .collect();
    if hosts.is_empty() {
        return vec![guide_item()];
    }
    util::finalize(items_from_hosts(&hosts, query), limit)
}

pub(crate) fn items_from_hosts(hosts: &[SshHost], query: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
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

fn guide_item() -> SearchItem {
    util::draft_item(ItemDraft {
        id: format!("{}:guide", META.id),
        title: MISSING_HOSTS_TITLE.to_owned(),
        subtitle: "Add a Host entry, then search again".to_owned(),
        kind: ItemKind::SystemCommand,
        icon_key: META.icon_key.to_owned(),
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
        badge: Some("SSH".to_owned()),
        score: 1,
        primary: ItemAction::CopyText {
            text: MISSING_HOSTS_TITLE.to_owned(),
        },
        secondary: Vec::new(),
    })
}

fn host_item(host: &SshHost, score: i64) -> SearchItem {
    let alias = host.alias.clone();
    let hostname = effective_hostname(host).to_owned();
    util::draft_item(ItemDraft {
        id: format!("{}:{alias}", META.id),
        title: alias.clone(),
        subtitle: host_subtitle(host),
        kind: ItemKind::SystemCommand,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: Some(host_preview(host)),
        badge: Some(host_badge(host)),
        score,
        primary: connect_action(&alias),
        secondary: vec![
            util::named(
                "copy-ssh",
                "Copy ssh Command",
                "⌘C",
                ItemAction::CopyText {
                    text: format!("ssh {alias}"),
                },
            ),
            util::named(
                "copy-hostname",
                "Copy HostName",
                "⌘⇧C",
                ItemAction::CopyText { text: hostname },
            ),
            util::named(
                "copy-scp",
                "Copy scp Template",
                "⌘⌥C",
                ItemAction::CopyText {
                    text: format!("scp ./file {alias}:~/"),
                },
            ),
        ],
    })
}

fn connect_action(alias: &str) -> ItemAction {
    ItemAction::ExecutePlugin {
        plugin_id: META.id.to_owned(),
        action_id: "connect".to_owned(),
        payload: alias.to_owned(),
    }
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

fn connecting_outcome(alias: &str) -> PluginActionOutcome {
    util::outcome(format!("Connecting to {alias}…"), true)
}

enum ConnectTarget {
    MacTerminal,
    MacITerm,
    MacGhostty,
    Linux { program: String },
    WindowsTerminal,
    WindowsCmd,
}

fn detect_target() -> ConnectTarget {
    match util::host_os() {
        HostOs::Macos => macos_target_from_hint(&preference_hint()),
        HostOs::Linux => ConnectTarget::Linux {
            program: resolve_linux_program(),
        },
        HostOs::Windows => {
            if util::find_executable(&["wt"], &[], &[]).is_some() {
                ConnectTarget::WindowsTerminal
            } else {
                ConnectTarget::WindowsCmd
            }
        }
    }
}

fn preference_hint() -> String {
    for key in ["SPARK_SSH_TERMINAL", "TERMINAL", "TERM_PROGRAM"] {
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
    }
    String::new()
}

fn macos_target_from_hint(hint: &str) -> ConnectTarget {
    let hint = hint.to_ascii_lowercase();
    if hint.contains("ghostty") {
        ConnectTarget::MacGhostty
    } else if hint.contains("iterm") {
        ConnectTarget::MacITerm
    } else {
        ConnectTarget::MacTerminal
    }
}

fn resolve_linux_program() -> String {
    if let Ok(value) = std::env::var("TERMINAL") {
        let trimmed = value.trim();
        if is_direct_program(trimmed) {
            return trimmed.to_owned();
        }
    }
    util::find_executable(
        &["x-terminal-emulator", "gnome-terminal", "konsole", "xterm"],
        &[],
        &[],
    )
    .map(|path| path.to_string_lossy().into_owned())
    .unwrap_or_else(|| "x-terminal-emulator".to_owned())
}

fn is_direct_program(program: &str) -> bool {
    if program.is_empty()
        || program.chars().any(char::is_whitespace)
        || program.contains('\n')
        || program.contains('\0')
    {
        return false;
    }
    !is_shell_program(program)
}

fn is_shell_program(program: &str) -> bool {
    matches!(
        program_name(program).as_str(),
        "sh" | "bash" | "zsh" | "fish" | "cmd" | "powershell" | "pwsh" | "command"
    )
}

fn program_name(program: &str) -> String {
    Path::new(program)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| program.to_owned())
        .to_ascii_lowercase()
}

fn connect_command(alias: &str, target: ConnectTarget) -> ShellCommand {
    match target {
        ConnectTarget::MacTerminal => {
            ShellCommand::new("osascript", ["-e", terminal_script(alias).as_str()])
        }
        ConnectTarget::MacITerm => {
            ShellCommand::new("osascript", ["-e", iterm_script(alias).as_str()])
        }
        ConnectTarget::MacGhostty => {
            ShellCommand::new("open", ["-na", "Ghostty", "--args", "-e", "ssh", alias])
        }
        ConnectTarget::Linux { program } => linux_launch(&program, alias),
        ConnectTarget::WindowsTerminal => ShellCommand::new("wt", ["ssh", alias]),
        ConnectTarget::WindowsCmd => ShellCommand::new("cmd", ["/C", "start", "ssh", alias]),
    }
}

fn linux_launch(program: &str, alias: &str) -> ShellCommand {
    if program_name(program).contains("gnome-terminal") {
        ShellCommand::new(program, ["--", "ssh", alias])
    } else {
        ShellCommand::new(program, ["-e", "ssh", alias])
    }
}

fn terminal_script(alias: &str) -> String {
    let command = applescript_string(&format!("ssh {alias}"));
    format!("tell application \"Terminal\"\nactivate\ndo script \"{command}\"\nend tell")
}

fn iterm_script(alias: &str) -> String {
    let command = applescript_string(&format!("ssh {alias}"));
    format!(
        "tell application \"iTerm\"\nactivate\ncreate window with default profile command \"{command}\"\nend tell"
    )
}

fn applescript_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
# comment only
Host early
    HostName 10.4.4.4

Host * # defaults
    User = ubuntu
    Port=22
    IdentityFile = "~/.ssh/id_ed25519"

Host prod-api # production
    HostName=10.0.1.5 # inline ip
    Port = 2222
    ProxyJump bastion

Host = web1 web2
    HostName 10.2.0.5
    User web

Host \
    continued-a continued-b
    HostName 10.5.5.5
    User cont

Host bastion
    HostName bastion

Host *.internal
    User wildcard-user
    HostName 10.9.9.9

Host !negated other-wild*.example
    User nope
    HostName 10.8.8.8

Match host *.evil
    User matched
    HostName 10.7.7.7

Host after-match
    HostName 10.6.6.6

Host only-defaults
    HostName 10.3.3.3

Host quoted
    HostName 10.9.1.1
    IdentityFile "~/.ssh/my key"
    User "ubuntu"
"#;

    fn parse_sample() -> Vec<SshHost> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config");
        std::fs::write(&path, SAMPLE).unwrap();
        parse_ssh_config_file(&path)
    }

    fn host<'a>(hosts: &'a [SshHost], alias: &str) -> &'a SshHost {
        hosts
            .iter()
            .find(|host| host.alias == alias)
            .unwrap_or_else(|| panic!("missing {alias}"))
    }

    fn item<'a>(items: &'a [SearchItem], title: &str) -> &'a SearchItem {
        items
            .iter()
            .find(|item| item.title == title)
            .unwrap_or_else(|| panic!("missing {title}"))
    }

    fn sorted_titles(items: &[SearchItem]) -> Vec<&str> {
        let mut titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
        titles.sort_unstable();
        titles
    }

    fn query_ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: match (trigger, terms) {
                (Some(trigger), "") => trigger.to_owned(),
                (Some(trigger), terms) => format!("{trigger} {terms}"),
                (None, terms) => terms.to_owned(),
            },
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 50,
        }
    }

    #[test]
    fn parses_comments_equals_multialias_defaults_and_skips_patterns() {
        let hosts = parse_sample();
        let aliases: Vec<&str> = hosts.iter().map(|host| host.alias.as_str()).collect();
        assert_eq!(
            aliases,
            [
                "early",
                "prod-api",
                "web1",
                "web2",
                "continued-a",
                "continued-b",
                "bastion",
                "after-match",
                "only-defaults",
                "quoted",
            ]
        );

        assert_eq!(
            host(&hosts, "early"),
            &SshHost {
                alias: "early".to_owned(),
                hostname: "10.4.4.4".to_owned(),
                user: "ubuntu".to_owned(),
                port: Some(22),
                identity_file: "~/.ssh/id_ed25519".to_owned(),
                proxy_jump: String::new(),
            }
        );
        assert_eq!(
            host(&hosts, "prod-api"),
            &SshHost {
                alias: "prod-api".to_owned(),
                hostname: "10.0.1.5".to_owned(),
                user: "ubuntu".to_owned(),
                port: Some(2222),
                identity_file: "~/.ssh/id_ed25519".to_owned(),
                proxy_jump: "bastion".to_owned(),
            }
        );
        assert_eq!(host(&hosts, "web1").user, "web");
        assert_eq!(host(&hosts, "web2").user, "web");
        assert_eq!(host(&hosts, "web1").hostname, "10.2.0.5");
        assert_eq!(host(&hosts, "web2").port, Some(22));
        assert_eq!(host(&hosts, "continued-a").user, "cont");
        assert_eq!(host(&hosts, "continued-b").hostname, "10.5.5.5");
        assert_eq!(host(&hosts, "bastion").user, "ubuntu");
        assert_eq!(host(&hosts, "bastion").hostname, "bastion");
        assert_eq!(host(&hosts, "after-match").user, "ubuntu");
        assert_eq!(host(&hosts, "after-match").hostname, "10.6.6.6");
        assert_eq!(host(&hosts, "only-defaults").hostname, "10.3.3.3");
        assert_eq!(host(&hosts, "quoted").identity_file, "~/.ssh/my key");
        assert_eq!(host(&hosts, "quoted").user, "ubuntu");
        assert!(hosts.iter().all(|host| {
            host.user != "wildcard-user"
                && host.user != "nope"
                && host.user != "matched"
                && host.hostname != "10.9.9.9"
                && host.hostname != "10.8.8.8"
                && host.hostname != "10.7.7.7"
        }));

        let items = items_from_hosts(&hosts, "");
        let prod = item(&items, "prod-api");
        assert_eq!(prod.subtitle, "ubuntu@10.0.1.5:2222 via bastion");
        assert_eq!(prod.badge.as_deref(), Some("10.0.1.5"));
        assert_eq!(prod.icon_key, "terminal");
        assert_eq!(prod.kind, ItemKind::SystemCommand);
        let preview = prod.preview_text.as_deref().unwrap();
        assert!(preview.contains("**Alias:** prod-api"));
        assert!(preview.contains("**HostName:** 10.0.1.5"));
        assert!(preview.contains("**User:** ubuntu"));
        assert!(preview.contains("**Port:** 2222"));
        assert!(preview.contains("**IdentityFile:** ~/.ssh/id_ed25519"));
        assert!(preview.contains("**ProxyJump:** bastion"));
        assert!(preview.contains("ssh prod-api"));
        assert!(matches!(
            &prod.primary_action,
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } if plugin_id == "ssh-connect" && action_id == "connect" && payload == "prod-api"
        ));
        assert_eq!(prod.secondary_actions.len(), 3);
        assert_eq!(prod.secondary_actions[0].label, "Copy ssh Command");
        assert_eq!(prod.secondary_actions[1].label, "Copy HostName");
        assert_eq!(prod.secondary_actions[2].label, "Copy scp Template");
        assert!(matches!(
            &prod.secondary_actions[0].action,
            ItemAction::CopyText { text } if text == "ssh prod-api"
        ));
        assert!(matches!(
            &prod.secondary_actions[1].action,
            ItemAction::CopyText { text } if text == "10.0.1.5"
        ));
        assert!(matches!(
            &prod.secondary_actions[2].action,
            ItemAction::CopyText { text } if text == "scp ./file prod-api:~/"
        ));

        let web = item(&items, "web1");
        assert_eq!(web.subtitle, "web@10.2.0.5");
        assert_eq!(web.badge.as_deref(), Some("10.2.0.5"));
        assert!(!web.subtitle.contains(":22"));
        let bastion = item(&items, "bastion");
        assert_eq!(bastion.subtitle, "ubuntu@bastion");
        assert_eq!(bastion.badge.as_deref(), Some("SSH"));
        assert_eq!(item(&items, "only-defaults").subtitle, "ubuntu@10.3.3.3");
    }

    #[test]
    fn include_globs_inherit_defaults_relative_to_ssh_dir() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let conf_d = root.join("conf.d");
        let extra = root.join("extra");
        let spaced = root.join("My Configs");
        std::fs::create_dir_all(&conf_d).unwrap();
        std::fs::create_dir_all(&extra).unwrap();
        std::fs::create_dir_all(&spaced).unwrap();
        let spaced_file = spaced.join("extra.conf");
        std::fs::write(&spaced_file, "Host spaced-host\n    HostName 10.9.9.2\n").unwrap();
        let config = format!(
            "\
Host pre-include\n\
    HostName 10.0.0.7\n\
Include conf.d/*.conf\n\
Include conf.d/a.conf\n\
Include /no/such/spark-ssh-include.conf\n\
Include conf.d/missing/*.conf\n\
Include \"{}\"\n\
Host local-only\n\
    HostName 10.0.0.8\n\
",
            spaced_file.display()
        );
        std::fs::write(root.join("config"), config).unwrap();
        std::fs::write(
            conf_d.join("a.conf"),
            "\
Host *\n\
    User ubuntu\n\
    Port 2200\n\
Host alpha\n\
    HostName 10.1.0.1\n\
    Port 2222\n\
Include extra/gamma.conf\n\
",
        )
        .unwrap();
        std::fs::write(
            conf_d.join("b.conf"),
            "\
Host beta\n\
    HostName 10.1.0.2\n\
    ProxyJump alpha\n\
Host *\n\
    IdentityFile ~/.ssh/id_ed25519\n\
",
        )
        .unwrap();
        std::fs::write(
            conf_d.join("c.conf"),
            "\
Host *.internal !negated\n\
    User skipped\n\
Host delta\n\
    HostName 10.1.0.4\n\
",
        )
        .unwrap();
        std::fs::write(
            conf_d.join("notes.txt"),
            "Host hidden-txt\n    HostName 10.9.9.8\n",
        )
        .unwrap();
        std::fs::write(
            conf_d.join(".hidden.conf"),
            "Host hidden-dot\n    HostName 10.9.9.7\n",
        )
        .unwrap();
        std::fs::write(
            extra.join("gamma.conf"),
            "Host gamma\n    HostName 10.1.0.3\n",
        )
        .unwrap();

        let hosts = parse_ssh_config_file(&root.join("config"));
        let mut aliases: Vec<&str> = hosts.iter().map(|host| host.alias.as_str()).collect();
        aliases.sort_unstable();
        assert_eq!(
            aliases,
            [
                "alpha",
                "beta",
                "delta",
                "gamma",
                "local-only",
                "pre-include",
                "spaced-host",
            ]
        );
        assert_eq!(hosts.iter().filter(|host| host.alias == "alpha").count(), 1);
        assert_eq!(host(&hosts, "alpha").user, "ubuntu");
        assert_eq!(host(&hosts, "alpha").port, Some(2222));
        assert_eq!(host(&hosts, "alpha").identity_file, "~/.ssh/id_ed25519");
        assert_eq!(host(&hosts, "beta").proxy_jump, "alpha");
        assert_eq!(host(&hosts, "beta").user, "ubuntu");
        assert_eq!(host(&hosts, "beta").port, Some(2200));
        assert_eq!(host(&hosts, "gamma").hostname, "10.1.0.3");
        assert_eq!(host(&hosts, "gamma").user, "ubuntu");
        assert_eq!(host(&hosts, "pre-include").user, "ubuntu");
        assert_eq!(host(&hosts, "local-only").port, Some(2200));
        assert_eq!(host(&hosts, "delta").user, "ubuntu");
        assert!(hosts.iter().all(|host| host.user != "skipped"));
        assert!(
            hosts
                .iter()
                .all(|host| host.alias != "hidden-txt" && host.alias != "hidden-dot")
        );
    }

    #[test]
    fn include_cycles_and_depth_are_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("cycle-a"),
            "\
Include cycle-a\n\
Include cycle-b\n\
Host cycle-a\n\
    HostName 10.2.0.1\n\
",
        )
        .unwrap();
        std::fs::write(
            root.join("cycle-b"),
            "\
Include cycle-a\n\
Host cycle-b\n\
    HostName 10.2.0.2\n\
",
        )
        .unwrap();
        let cycled = parse_ssh_config_file(&root.join("cycle-a"));
        let mut cycle_aliases: Vec<&str> = cycled.iter().map(|host| host.alias.as_str()).collect();
        cycle_aliases.sort_unstable();
        assert_eq!(cycle_aliases, ["cycle-a", "cycle-b"]);

        for level in 0..=6 {
            let mut body = String::new();
            if level < 6 {
                body.push_str(&format!("Include d{}\n", level + 1));
            }
            body.push_str(&format!("Host level{level}\n    HostName 10.8.0.{level}\n"));
            std::fs::write(root.join(format!("d{level}")), body).unwrap();
        }
        let nested = parse_ssh_config_file(&root.join("d0"));
        let nested_aliases: Vec<&str> = nested.iter().map(|host| host.alias.as_str()).collect();
        for level in 0..=4 {
            assert!(
                nested_aliases.contains(&format!("level{level}").as_str()),
                "expected level{level}, got {nested_aliases:?}"
            );
        }
        assert!(
            !nested_aliases
                .iter()
                .any(|alias| *alias == "level5" || *alias == "level6")
        );
    }

    #[test]
    fn fuzzy_search_matches_alias_ip_user_and_proxy() {
        let hosts = parse_sample();
        assert_eq!(
            sorted_titles(&items_from_hosts(&hosts, "10.0.1")),
            ["prod-api"]
        );
        assert_eq!(sorted_titles(&items_from_hosts(&hosts, "web1")), ["web1"]);
        assert_eq!(
            sorted_titles(&items_from_hosts(&hosts, "web")),
            ["web1", "web2"]
        );
        assert_eq!(
            sorted_titles(&items_from_hosts(&hosts, "10.2.0.5")),
            ["web1", "web2"]
        );
        assert_eq!(
            sorted_titles(&items_from_hosts(&hosts, "ubuntu")),
            [
                "after-match",
                "bastion",
                "early",
                "only-defaults",
                "prod-api",
                "quoted",
            ]
        );
        let proxy_items = items_from_hosts(&hosts, "bastion");
        let proxy_hits = sorted_titles(&proxy_items);
        assert!(proxy_hits.contains(&"prod-api"));
        assert!(proxy_hits.contains(&"bastion"));
        assert!(items_from_hosts(&hosts, "no-such-host-xyz").is_empty());
    }

    #[test]
    fn alias_validation_rejects_injection() {
        assert!(is_valid_alias("prod-api"));
        assert!(is_valid_alias("web_1.internal"));
        assert!(is_valid_alias("A1"));
        for rejected in [
            "-oProxyCommand=...",
            "; rm -rf",
            "has space",
            "quote\"d",
            "quote'd",
            "",
            "-host",
            "a;b",
            "$(rm)",
            "ok`id`",
            "a\nb",
        ] {
            assert!(!is_valid_alias(rejected), "{rejected}");
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config");
        std::fs::write(
            &path,
            "\
Host -oProxyCommand=calc \"evil rm\"\n\
    HostName 10.0.0.1\n\
Host ok-host\n\
    HostName 10.0.0.2\n\
",
        )
        .unwrap();
        let hosts = parse_ssh_config_file(&path);
        assert!(hosts.iter().any(|host| host.alias == "-oProxyCommand=calc"));
        let items = items_from_hosts(&hosts, "");
        assert_eq!(sorted_titles(&items), ["ok-host"]);
        assert!(matches!(
            &items[0].primary_action,
            ItemAction::ExecutePlugin { payload, .. } if payload == "ok-host"
        ));
    }

    #[test]
    fn metadata_and_global_queries() {
        let plugin = SshConnectPlugin::new();
        let meta = plugin.meta();
        assert_eq!(meta.id, "ssh-connect");
        assert_eq!(meta.name, "SSH Connect");
        assert_eq!(
            meta.description,
            "Search ~/.ssh/config hosts and connect in terminal"
        );
        assert_eq!(meta.trigger, "ssh");
        assert_eq!(meta.icon_key, "terminal");
        assert_eq!(meta.accent_hex, "#14B8A6");
        assert_eq!(meta.category, "Developer");
        assert_eq!(meta.placeholder, "Search SSH hosts by alias, IP, or user");
        assert_eq!(meta.debounce_ms, 0);

        for query in ["ssh", "SSH", "Ssh", "  ssh  ", "连接服务器", "远程连接"] {
            assert!(matches_global_query(query), "{query}");
        }
        for query in [
            "",
            "ss",
            "sshd",
            "ssh prod",
            "连接",
            "远程",
            "连接服务器吗",
            "远程连接服务器",
            "git status",
            "scp host",
        ] {
            assert!(!matches_global_query(query), "{query}");
        }
    }

    #[test]
    fn terminal_commands_are_argv_not_a_shell() {
        let terminal = connect_command("prod-api", ConnectTarget::MacTerminal);
        assert_eq!(terminal.program, "osascript");
        assert_eq!(terminal.args[0], "-e");
        assert!(terminal.args[1].contains("tell application \"Terminal\""));
        assert!(terminal.args[1].contains("do script \"ssh prod-api\""));
        assert!(!terminal.args[1].contains("do shell script"));
        assert!(!terminal.args.iter().any(|arg| arg.contains(';')));

        let iterm = connect_command("prod-api", ConnectTarget::MacITerm);
        assert_eq!(iterm.program, "osascript");
        assert!(iterm.args[1].contains("tell application \"iTerm\""));
        assert!(iterm.args[1].contains("ssh prod-api"));
        assert!(!iterm.args[1].contains("do shell script"));

        assert_eq!(
            connect_command("prod-api", ConnectTarget::MacGhostty),
            ShellCommand::new(
                "open",
                ["-na", "Ghostty", "--args", "-e", "ssh", "prod-api"]
            )
        );
        assert_eq!(
            connect_command(
                "box",
                ConnectTarget::Linux {
                    program: "gnome-terminal".to_owned(),
                }
            ),
            ShellCommand::new("gnome-terminal", ["--", "ssh", "box"])
        );
        assert_eq!(
            connect_command(
                "box",
                ConnectTarget::Linux {
                    program: "/usr/bin/gnome-terminal".to_owned(),
                }
            ),
            ShellCommand::new("/usr/bin/gnome-terminal", ["--", "ssh", "box"])
        );
        assert_eq!(
            connect_command(
                "box",
                ConnectTarget::Linux {
                    program: "xterm".to_owned(),
                }
            ),
            ShellCommand::new("xterm", ["-e", "ssh", "box"])
        );
        assert_eq!(
            connect_command(
                "box",
                ConnectTarget::Linux {
                    program: "konsole".to_owned(),
                }
            ),
            ShellCommand::new("konsole", ["-e", "ssh", "box"])
        );
        assert_eq!(
            connect_command(
                "box",
                ConnectTarget::Linux {
                    program: "x-terminal-emulator".to_owned(),
                }
            ),
            ShellCommand::new("x-terminal-emulator", ["-e", "ssh", "box"])
        );
        assert_eq!(
            connect_command("box", ConnectTarget::WindowsTerminal),
            ShellCommand::new("wt", ["ssh", "box"])
        );
        assert_eq!(
            connect_command("box", ConnectTarget::WindowsCmd),
            ShellCommand::new("cmd", ["/C", "start", "ssh", "box"])
        );

        let outcome = connecting_outcome("prod-api");
        assert!(outcome.close_launcher);
        assert_eq!(outcome.toast.as_deref(), Some("Connecting to prod-api…"));
    }

    #[tokio::test]
    async fn missing_config_returns_guide_and_query_filters() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("no-config");
        assert!(parse_ssh_config_file(&missing).is_empty());
        let plugin = SshConnectPlugin::with_config(missing);
        let cancel = CancellationToken::new();
        let guide = plugin.run_query(&query_ctx(Some("ssh"), ""), &cancel).await;
        assert_eq!(guide.len(), 1);
        assert_eq!(guide[0].title, MISSING_HOSTS_TITLE);

        let empty = dir.path().join("config");
        std::fs::write(&empty, "# empty\nHost *\n    User ubuntu\n").unwrap();
        let plugin = SshConnectPlugin::with_config(empty.clone());
        let guide = plugin
            .run_query(&query_ctx(Some("ssh"), "prod"), &cancel)
            .await;
        assert_eq!(guide.len(), 1);
        assert_eq!(guide[0].title, MISSING_HOSTS_TITLE);

        std::fs::write(&empty, SAMPLE).unwrap();
        let plugin = SshConnectPlugin::with_config(empty);
        let filtered = plugin
            .run_query(&query_ctx(Some("ssh"), "10.0.1"), &cancel)
            .await;
        assert_eq!(sorted_titles(&filtered), ["prod-api"]);
        let global = plugin
            .run_query(&query_ctx(None, "连接服务器"), &cancel)
            .await;
        assert!(global.len() > 1);
        assert!(global.iter().any(|item| item.title == "prod-api"));
    }

    #[tokio::test]
    async fn execute_rejects_unsafe_aliases_without_launching() {
        let plugin = SshConnectPlugin::new();
        let cancel = CancellationToken::new();
        for payload in [
            "-oProxyCommand=...",
            "; rm -rf",
            "has space",
            "quote\"d",
            "quote'd",
            "",
            "-host",
        ] {
            let err = plugin
                .run_execute("connect", payload, &cancel)
                .await
                .expect_err(payload);
            assert!(err.to_string().contains("invalid"), "{payload}: {err}");
        }
        let err = plugin
            .run_execute("destroy", "prod-api", &cancel)
            .await
            .expect_err("unknown action");
        assert!(err.to_string().contains("unsupported"), "{err}");

        let canceled = CancellationToken::new();
        canceled.cancel();
        let err = plugin
            .run_execute("connect", "prod-api", &canceled)
            .await
            .expect_err("cancelled");
        assert!(err.to_string().contains("cancelled"), "{err}");
    }
}
