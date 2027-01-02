//! SSH host accumulation, wildcard/negation pattern inheritance, and `%h` expansion.

use std::collections::HashSet;

use super::SshHost;
use super::paths::glob_match;

#[derive(Debug, Clone, Default)]
pub(super) struct HostSettings {
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
    pub identity_file: Option<String>,
    pub proxy_jump: Option<String>,
    pub proxy_cleared: bool,
}

impl HostSettings {
    pub fn fill_from(&mut self, other: &HostSettings) {
        if self.hostname.is_none() {
            self.hostname.clone_from(&other.hostname);
        }
        if self.user.is_none() {
            self.user.clone_from(&other.user);
        }
        if self.port.is_none() {
            self.port = other.port;
        }
        if self.identity_file.is_none() {
            self.identity_file.clone_from(&other.identity_file);
        }
        if self.proxy_jump.is_none() && !self.proxy_cleared {
            if other.proxy_cleared {
                self.proxy_cleared = true;
            } else {
                self.proxy_jump.clone_from(&other.proxy_jump);
            }
        }
    }

    pub fn set_port(&mut self, value: &str) {
        if self.port.is_some() {
            return;
        }
        if let Ok(port) = value.parse::<u16>()
            && port > 0
        {
            self.port = Some(port);
        }
    }

    pub fn set_proxy(&mut self, value: &str) {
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

pub(super) struct PartialHost {
    pub alias: String,
    pub settings: HostSettings,
}

impl PartialHost {
    fn into_host(self) -> SshHost {
        let hostname = self
            .settings
            .hostname
            .map(|raw| expand_hostname_tokens(&raw, &self.alias))
            .unwrap_or_default();
        SshHost {
            alias: self.alias,
            hostname,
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

fn expand_hostname_tokens(raw: &str, alias: &str) -> String {
    if !raw.contains('%') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '%' {
            match chars.peek().copied() {
                Some('%') => {
                    chars.next();
                    out.push('%');
                }
                Some('h') => {
                    chars.next();
                    out.push_str(alias);
                }
                _ => out.push('%'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

#[derive(Clone)]
pub(super) struct PatternRule {
    pub patterns: Vec<String>,
    pub settings: HostSettings,
}

#[derive(Default)]
pub(super) struct Acc {
    pub visited: HashSet<String>,
    pub hosts: Vec<PartialHost>,
    pub patterns: Vec<PatternRule>,
    pub defaults: HostSettings,
}

impl Acc {
    pub fn finish(mut self) -> Vec<SshHost> {
        for host in &mut self.hosts {
            for rule in &self.patterns {
                if patterns_match_alias(&rule.patterns, &host.alias) {
                    host.settings.fill_from(&rule.settings);
                }
            }
            host.settings.fill_from(&self.defaults);
        }
        self.hosts.into_iter().map(PartialHost::into_host).collect()
    }
}

fn patterns_match_alias(patterns: &[String], alias: &str) -> bool {
    let mut positive_hit = false;
    for pattern in patterns {
        if let Some(negated) = pattern.strip_prefix('!') {
            if !negated.is_empty() && glob_match(negated, alias) {
                return false;
            }
        } else if glob_match(pattern, alias) {
            positive_hit = true;
        }
    }
    positive_hit
}

#[derive(Clone)]
enum Targets {
    Prelude,
    DefaultsOnly,
    Rules {
        aliases: Vec<String>,
        patterns: Vec<String>,
        also_defaults: bool,
    },
    Ignore,
}

pub(super) struct Frame {
    targets: Targets,
    settings: HostSettings,
}

impl Frame {
    pub fn prelude() -> Self {
        Self {
            targets: Targets::Prelude,
            settings: HostSettings::default(),
        }
    }

    pub fn ignore() -> Self {
        Self {
            targets: Targets::Ignore,
            settings: HostSettings::default(),
        }
    }

    pub fn from_patterns(args: &[String]) -> Self {
        let mut aliases = Vec::new();
        let mut star = false;
        let mut has_wildcard_or_neg = false;
        for pattern in args {
            if pattern == "*" {
                star = true;
            } else if is_skipped_pattern(pattern) {
                has_wildcard_or_neg = true;
            } else {
                aliases.push(pattern.clone());
            }
        }
        let has_positive_non_star = args
            .iter()
            .any(|p| p != "*" && !p.starts_with('!') && !p.is_empty());
        let rule_patterns = if has_wildcard_or_neg && has_positive_non_star {
            args.iter().filter(|p| p.as_str() != "*").cloned().collect()
        } else {
            Vec::new()
        };
        let targets = if !aliases.is_empty() || !rule_patterns.is_empty() {
            Targets::Rules {
                aliases,
                patterns: rule_patterns,
                also_defaults: star && !args.iter().any(|p| p.starts_with('!')),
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

    pub fn flush(&mut self, acc: &mut Acc) {
        let settings = std::mem::take(&mut self.settings);
        match &self.targets {
            Targets::Prelude | Targets::DefaultsOnly => acc.defaults.fill_from(&settings),
            Targets::Rules {
                aliases,
                patterns,
                also_defaults,
            } => {
                if *also_defaults {
                    acc.defaults.fill_from(&settings);
                }
                for alias in aliases {
                    upsert_host(&mut acc.hosts, alias, &settings);
                }
                if !patterns.is_empty() {
                    acc.patterns.push(PatternRule {
                        patterns: patterns.clone(),
                        settings,
                    });
                }
            }
            Targets::Ignore => {}
        }
    }

    pub fn commit(&mut self, acc: &mut Acc) {
        self.flush(acc);
        self.targets = Targets::Ignore;
    }

    pub fn apply(&mut self, key: &str, args: &[String]) {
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
    if slot.is_none() && !value.is_empty() {
        *slot = Some(value.to_owned());
    }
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
