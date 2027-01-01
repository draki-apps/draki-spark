//! OpenSSH client config reader. Includes stay inside `{home}/.ssh`.

use std::collections::HashSet;

use spark_plugin_guest::{FsDirEntry, HostApi};

/// Root config is depth 0. Included files are parsed through this depth and no further.
pub(crate) const MAX_INCLUDE_DEPTH: usize = 4;
const MAX_CONFIG_FILES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SshHost {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: Option<u16>,
    pub identity_file: String,
    pub proxy_jump: String,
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

pub(crate) trait ConfigFs {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    fn is_file(&self, path: &str) -> bool;
    fn list(&self, path: &str) -> Vec<String>;
}

pub(crate) struct HostFs<'a, H: HostApi>(pub(crate) &'a H);

impl<H: HostApi> ConfigFs for HostFs<'_, H> {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.fs_read_bytes(path).ok()
    }

    fn is_file(&self, path: &str) -> bool {
        self.0
            .fs_stat(path)
            .ok()
            .is_some_and(|stat| stat.exists && stat.is_file)
    }

    fn list(&self, path: &str) -> Vec<String> {
        self.0
            .fs_list_dir(path)
            .unwrap_or_default()
            .into_iter()
            .map(|entry: FsDirEntry| entry.name)
            .collect()
    }
}

/// Reads an OpenSSH client config. Missing files yield an empty list.
///
/// `Include` paths are absolute, `~/...`, or relative to `ssh_dir` (`{home}/.ssh`).
/// Globs expand without a shell. Cycles, nests deeper than [`MAX_INCLUDE_DEPTH`],
/// and paths that leave `ssh_dir` are skipped.
pub(crate) fn parse_ssh_config(fs: &impl ConfigFs, path: &str, home: &str) -> Vec<SshHost> {
    let ssh_dir = paths::parent_dir(path);
    let mut acc = Acc::default();
    parse_file(fs, path, &ssh_dir, home, 0, &mut acc);
    acc.finish()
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
    visited: HashSet<String>,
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

fn parse_file(
    fs: &impl ConfigFs,
    path: &str,
    ssh_dir: &str,
    home: &str,
    depth: usize,
    acc: &mut Acc,
) {
    if depth > MAX_INCLUDE_DEPTH || acc.visited.len() >= MAX_CONFIG_FILES {
        return;
    }
    let Some(canonical) = canonical_inside(path, ssh_dir) else {
        return;
    };
    if !fs.is_file(&canonical) || !acc.visited.insert(canonical.clone()) {
        return;
    }
    let Some(bytes) = fs.read(&canonical) else {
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
                    for include_path in expand_include_pattern(fs, pattern, ssh_dir, home) {
                        parse_file(fs, &include_path, ssh_dir, home, depth + 1, acc);
                    }
                }
            }
            _ => frame.apply(&key, &args),
        }
    }
    frame.commit(acc);
}

mod lex;
mod paths;
use lex::{logical_lines, tokenize_line};
use paths::{canonical_inside, expand_include_pattern};
#[cfg(test)]
pub(crate) use paths::{component_matches, glob_match};
