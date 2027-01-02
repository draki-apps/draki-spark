use std::collections::HashMap;

use spark_plugin_guest::{ActiveContext, ExecRequest, FsDirEntry, FsStat, HostApi};

use crate::parse::SshHost;

pub(crate) use crate::items::{MISSING_HOSTS_TITLE, items_from_hosts, matches_global_query};
pub(crate) use crate::launch::{applescript_string, connect_command};
pub(crate) use crate::parse::{
    MAX_INCLUDE_DEPTH, component_matches, glob_match, is_valid_alias, parse_ssh_config,
};
pub(crate) use spark_plugin_guest::{ActionKind, QueryInput};

pub(crate) const HOME: &str = "/var/spark";
pub(crate) const SSH: &str = "/var/spark/.ssh";

pub(crate) struct MemFs {
    files: HashMap<String, String>,
    dirs: HashMap<String, Vec<String>>,
}

impl MemFs {
    pub(crate) fn new(files: &[(&str, &str)]) -> Self {
        let mut store = HashMap::new();
        for (path, body) in files {
            store.insert(normalize_key(path), (*body).to_owned());
        }
        let mut fs = Self {
            files: store,
            dirs: HashMap::new(),
        };
        fs.rebuild_dirs();
        fs
    }

    fn rebuild_dirs(&mut self) {
        self.dirs.clear();
        let paths: Vec<String> = self.files.keys().cloned().collect();
        for path in paths {
            let mut cursor = parent_of(&path);
            let mut child = path.clone();
            while cursor != child {
                let name = child.rsplit('/').next().unwrap_or(&child).to_owned();
                let entry = self.dirs.entry(cursor.clone()).or_default();
                if !entry.contains(&name) {
                    entry.push(name);
                }
                if cursor == "/" || cursor.ends_with(":/") || cursor.is_empty() {
                    break;
                }
                child = cursor.clone();
                cursor = parent_of(&cursor);
            }
        }
    }
}

impl HostApi for MemFs {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "linux".to_owned(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: Some("gnome-terminal".to_owned()),
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: format!("{HOME}/.config"),
            cache_dir: format!("{HOME}/.cache"),
            home_dir: Some(HOME.to_owned()),
            desktop_dir: None,
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        if path.starts_with("/C:") || path.starts_with("/c:") {
            return Err(format!("invalid leading slash on Windows path: {path}"));
        }
        let key = normalize_key(path);
        let is_file = self.files.contains_key(&key);
        let is_dir = self.dirs.contains_key(&key);
        Ok(FsStat {
            exists: is_file || is_dir,
            is_dir,
            is_file,
            size: self
                .files
                .get(&key)
                .map(|text| text.len() as u64)
                .unwrap_or(0),
            modified_ms: 0,
        })
    }

    fn fs_list_dir(&self, path: &str) -> Result<Vec<FsDirEntry>, String> {
        if path.starts_with("/C:") || path.starts_with("/c:") {
            return Err(format!("invalid leading slash on Windows path: {path}"));
        }
        let key = normalize_key(path);
        let names = self.dirs.get(&key).cloned().unwrap_or_default();
        Ok(names
            .into_iter()
            .map(|name| {
                let child = join(&key, &name);
                FsDirEntry {
                    is_dir: self.dirs.contains_key(&child),
                    size: self
                        .files
                        .get(&child)
                        .map(|text| text.len() as u64)
                        .unwrap_or(0),
                    path: child,
                    name,
                }
            })
            .collect())
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        if path.starts_with("/C:") || path.starts_with("/c:") {
            return Err(format!("invalid leading slash on Windows path: {path}"));
        }
        self.files
            .get(&normalize_key(path))
            .map(|text| text.as_bytes().to_vec())
            .ok_or_else(|| format!("missing {path}"))
    }

    fn spawn_detached(&self, _req: &ExecRequest) -> Result<(), String> {
        Ok(())
    }
}

impl crate::parse::ConfigFs for MemFs {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        HostApi::fs_read_bytes(self, path).ok()
    }

    fn is_file(&self, path: &str) -> bool {
        HostApi::fs_stat(self, path)
            .ok()
            .is_some_and(|stat| stat.is_file)
    }

    fn list(&self, path: &str) -> Vec<String> {
        HostApi::fs_list_dir(self, path)
            .unwrap_or_default()
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    }
}

pub(crate) fn normalize_key(path: &str) -> String {
    let bytes = path.as_bytes();
    let drive = if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        Some(&path[..2])
    } else {
        None
    };
    let body = if drive.is_some() { &path[2..] } else { path };
    let mut parts = Vec::new();
    for part in body.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            parts.pop();
            continue;
        }
        parts.push(part);
    }
    if let Some(prefix) = drive {
        if parts.is_empty() {
            format!("{prefix}/")
        } else {
            format!("{prefix}/{}", parts.join("/"))
        }
    } else {
        format!("/{}", parts.join("/"))
    }
}

pub(crate) fn parent_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) | None => "/".to_owned(),
        Some(index) => {
            let head = &trimmed[..index];
            if head.len() == 2 && head.as_bytes()[1] == b':' {
                format!("{head}/")
            } else {
                head.to_owned()
            }
        }
    }
}

pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir == "/" || dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

pub(crate) fn parse(files: &[(&str, &str)]) -> Vec<SshHost> {
    let fs = MemFs::new(files);
    parse_ssh_config(&fs, &format!("{SSH}/config"), HOME)
}

pub(crate) fn host<'a>(hosts: &'a [SshHost], alias: &str) -> &'a SshHost {
    hosts.iter().find(|host| host.alias == alias).expect(alias)
}
