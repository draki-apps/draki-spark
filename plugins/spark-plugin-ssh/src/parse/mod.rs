//! OpenSSH client config reader. Includes stay inside `{home}/.ssh`.

use spark_plugin_guest::{FsDirEntry, HostApi};

mod lex;
mod paths;
mod rules;

use lex::{logical_lines, tokenize_line};
use paths::{canonical_inside, expand_include_pattern};
#[cfg(test)]
pub(crate) use paths::{component_matches, glob_match};
use rules::{Acc, Frame};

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
                frame.flush(acc);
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
