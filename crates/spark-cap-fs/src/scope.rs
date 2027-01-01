use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::pathutil::{
    is_credential_file, is_explicit_config_credential, join_relative, resolve_path,
};
use crate::types::FsScope;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Intent {
    Read,
    Write,
    Stat,
}

#[derive(Debug, Clone)]
pub(crate) struct Access {
    pub path: PathBuf,
    pub exists: bool,
}

#[derive(Debug)]
enum Grant {
    /// `candidate.starts_with(root)` after both sides are resolved.
    Tree {
        root: PathBuf,
        block_credentials: bool,
    },
    /// Exactly one file, such as an active file or `$CONFIG/webdav.json`.
    Exact(PathBuf),
}

impl FsScope {
    /// Scope rooted at host directories. Desktop and home come from `dirs`.
    pub fn new(allowed_paths: Vec<String>, config_dir: PathBuf, cache_dir: PathBuf) -> Self {
        Self {
            allowed_paths,
            active_files: Vec::new(),
            active_dir: None,
            config_dir,
            cache_dir,
            desktop_dir: dirs::desktop_dir(),
            home_dir: dirs::home_dir(),
        }
    }

    pub(crate) fn authorize(&self, path: &Path, intent: Intent) -> anyhow::Result<Access> {
        let (resolved, exists) = resolve_path(path)?;
        let grants = self.grants()?;
        let mut opened = false;
        let mut blocked = false;
        for grant in &grants {
            match grant {
                Grant::Exact(root) => {
                    let (root, _) = resolve_path(root)?;
                    if resolved == root {
                        opened = true;
                    }
                }
                Grant::Tree {
                    root,
                    block_credentials,
                } => {
                    let (root, _) = resolve_path(root)?;
                    if resolved.starts_with(&root) {
                        if *block_credentials && is_credential_file(&resolved) {
                            blocked = true;
                        } else {
                            opened = true;
                        }
                    }
                }
            }
        }
        if !opened && blocked {
            anyhow::bail!("credential file blocked");
        }
        if !opened {
            anyhow::bail!("outside the allowed scope");
        }
        if !exists && matches!(intent, Intent::Read) {
            anyhow::bail!("path does not exist");
        }
        Ok(Access {
            path: resolved,
            exists,
        })
    }

    fn grants(&self) -> anyhow::Result<Vec<Grant>> {
        let mut grants = Vec::new();
        for token in &self.allowed_paths {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            if token.as_bytes().contains(&0) {
                anyhow::bail!("scope contains a NUL byte");
            }
            self.push_token(&mut grants, token)?;
        }
        Ok(grants)
    }

    fn push_token(&self, grants: &mut Vec<Grant>, token: &str) -> anyhow::Result<()> {
        if token == "$ACTIVE_CONTEXT" {
            if let Some(dir) = &self.active_dir {
                grants.push(Grant::Tree {
                    root: dir.clone(),
                    block_credentials: false,
                });
            }
            for file in &self.active_files {
                grants.push(Grant::Exact(file.clone()));
            }
            return Ok(());
        }
        if token == "$CONFIG" {
            grants.push(Grant::Tree {
                root: self.config_dir.clone(),
                block_credentials: true,
            });
            return Ok(());
        }
        if let Some(rel) = token.strip_prefix("$CONFIG/") {
            let path = join_relative(&self.config_dir, rel)?;
            if is_explicit_config_credential(rel) {
                grants.push(Grant::Exact(path));
            } else {
                grants.push(Grant::Tree {
                    root: path,
                    block_credentials: true,
                });
            }
            return Ok(());
        }
        if token == "$CACHE" {
            grants.push(Grant::Tree {
                root: self.cache_dir.clone(),
                block_credentials: false,
            });
            return Ok(());
        }
        if token == "$DESKTOP" {
            let desktop = self
                .desktop_dir
                .as_ref()
                .context("desktop directory is unavailable")?;
            grants.push(Grant::Tree {
                root: desktop.clone(),
                block_credentials: false,
            });
            return Ok(());
        }
        if token == "~" || token == "~/" {
            let home = self
                .home_dir
                .as_ref()
                .context("home directory is unavailable")?;
            grants.push(Grant::Tree {
                root: home.clone(),
                block_credentials: false,
            });
            return Ok(());
        }
        if let Some(rel) = token.strip_prefix("~/") {
            let home = self
                .home_dir
                .as_ref()
                .context("home directory is unavailable")?;
            grants.push(Grant::Tree {
                root: join_relative(home, rel)?,
                block_credentials: false,
            });
            return Ok(());
        }
        let path = PathBuf::from(token);
        if path.is_absolute() {
            grants.push(Grant::Tree {
                root: path,
                block_credentials: false,
            });
            return Ok(());
        }
        anyhow::bail!("unknown scope token {token}");
    }
}
