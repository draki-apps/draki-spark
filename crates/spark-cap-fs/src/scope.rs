use std::path::{Path, PathBuf};

use crate::pathutil::{
    is_credential_file, is_explicit_config_credential, join_relative, path_eq_for_host,
    path_starts_with_for_host, resolve_path,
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
    /// `path_starts_with_for_host(candidate, root)` after both sides are resolved.
    Tree {
        root: PathBuf,
        block_credentials: bool,
    },
    /// Exactly one file, such as an active file or `$CONFIG/webdav.json`.
    Exact(PathBuf),
}

pub(crate) fn media_capture_dir() -> PathBuf {
    std::env::temp_dir().join(format!("spark-media-capture-{}", std::process::id()))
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
        let local_data = dirs::data_local_dir();
        let data = dirs::data_dir();
        self.authorize_with_data_dirs(path, intent, local_data.as_deref(), data.as_deref())
    }

    pub(crate) fn authorize_with_data_dirs(
        &self,
        path: &Path,
        intent: Intent,
        local_data_dir: Option<&Path>,
        data_dir: Option<&Path>,
    ) -> anyhow::Result<Access> {
        let (resolved, exists) = resolve_path(path)?;
        let grants = self.grants_with_data_dirs(local_data_dir, data_dir)?;
        let mut opened = false;
        let mut blocked = false;
        for grant in &grants {
            match grant {
                Grant::Exact(root) => {
                    let (root, _) = resolve_path(root)?;
                    if path_eq_for_host(&resolved, &root) {
                        opened = true;
                    }
                }
                Grant::Tree {
                    root,
                    block_credentials,
                } => {
                    let (root, _) = resolve_path(root)?;
                    if path_starts_with_for_host(&resolved, &root) {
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

    fn grants_with_data_dirs(
        &self,
        local_data_dir: Option<&Path>,
        data_dir: Option<&Path>,
    ) -> anyhow::Result<Vec<Grant>> {
        let mut grants = Vec::new();
        for token in &self.allowed_paths {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            if token.as_bytes().contains(&0) {
                anyhow::bail!("scope contains a NUL byte");
            }
            self.push_token(&mut grants, token, local_data_dir, data_dir)?;
        }
        Ok(grants)
    }

    fn push_token(
        &self,
        grants: &mut Vec<Grant>,
        token: &str,
        local_data_dir: Option<&Path>,
        data_dir: Option<&Path>,
    ) -> anyhow::Result<()> {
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
        if let Some(rel) = strip_named_token(token, "$CONFIG") {
            match rel {
                None => grants.push(Grant::Tree {
                    root: self.config_dir.clone(),
                    block_credentials: true,
                }),
                Some(rel) => {
                    let path = join_relative(&self.config_dir, rel)?;
                    if is_explicit_config_credential(rel) {
                        grants.push(Grant::Exact(path));
                    } else {
                        grants.push(Grant::Tree {
                            root: path,
                            block_credentials: true,
                        });
                    }
                }
            }
            return Ok(());
        }
        if token == "$MEDIA_CAPTURE" {
            grants.push(Grant::Tree {
                root: media_capture_dir(),
                block_credentials: false,
            });
            return Ok(());
        }
        if push_named_dir_token(grants, token, "$CACHE", Some(&self.cache_dir))?
            || push_named_dir_token(grants, token, "$DESKTOP", self.desktop_dir.as_deref())?
            || push_named_dir_token(grants, token, "$LOCALAPPDATA", local_data_dir)?
            || push_named_dir_token(grants, token, "$APPDATA", data_dir)?
            || push_named_dir_token(grants, token, "~", self.home_dir.as_deref())?
        {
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

fn strip_named_token<'a>(token: &'a str, name: &str) -> Option<Option<&'a str>> {
    if token == name {
        return Some(None);
    }
    let rest = token.strip_prefix(name)?;
    let rel = rest.strip_prefix('/').or_else(|| rest.strip_prefix('\\'))?;
    if rel.is_empty() {
        Some(None)
    } else {
        Some(Some(rel))
    }
}

fn push_named_dir_token(
    grants: &mut Vec<Grant>,
    token: &str,
    name: &str,
    base_dir: Option<&Path>,
) -> anyhow::Result<bool> {
    let Some(rel) = strip_named_token(token, name) else {
        return Ok(false);
    };
    match rel {
        None => {
            if let Some(root) = base_dir {
                grants.push(Grant::Tree {
                    root: root.to_path_buf(),
                    block_credentials: false,
                });
            }
        }
        Some(rel) => {
            let _ = join_relative(Path::new("/"), rel)?;
            if let Some(root) = base_dir {
                grants.push(Grant::Tree {
                    root: join_relative(root, rel)?,
                    block_credentials: false,
                });
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use crate::fs_stat;

    #[test]
    fn localappdata_and_appdata_tokens_authorize_trees_and_subpaths() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = tmp.path().join("cfg");
        let cache = tmp.path().join("cache");
        let local_app = tmp.path().join("local_appdata");
        let roaming_app = tmp.path().join("roaming_appdata");
        let outside = tmp.path().join("outside");
        for dir in [&cfg, &cache, &local_app, &roaming_app, &outside] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let chrome_file = local_app.join("Google/Chrome/Bookmarks");
        let code_file = roaming_app.join("Code/User/settings.json");
        let other_local = local_app.join("Other/secret.db");
        for file in [&chrome_file, &code_file, &other_local] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"{}").unwrap();
        }

        let check = |s: &FsScope, p: &Path, i: Intent| {
            s.authorize_with_data_dirs(p, i, Some(&local_app), Some(&roaming_app))
        };

        let mut scope = FsScope::new(
            vec!["$LOCALAPPDATA".into(), "$APPDATA".into()],
            cfg,
            cache.clone(),
        );
        assert!(check(&scope, &chrome_file, Intent::Read).is_ok());
        assert!(check(&scope, &code_file, Intent::Read).is_ok());
        assert!(check(&scope, &outside.join("nope.txt"), Intent::Stat).is_err());

        scope.allowed_paths = vec![
            "$LOCALAPPDATA/Google/Chrome".into(),
            r"$APPDATA\Code\User".into(),
        ];
        assert!(check(&scope, &chrome_file, Intent::Read).is_ok());
        assert!(check(&scope, &code_file, Intent::Read).is_ok());
        assert!(check(&scope, &other_local, Intent::Read).is_err());

        scope.allowed_paths = vec!["$LOCALAPPDATA".into(), "$APPDATA".into(), "$CACHE".into()];
        assert!(
            scope
                .authorize_with_data_dirs(&chrome_file, Intent::Read, None, None)
                .is_err()
        );
        assert!(
            scope
                .authorize_with_data_dirs(&cache.join("ok"), Intent::Write, None, None)
                .is_ok()
        );

        for bad in [
            "$LOCALAPPDATA/../outside",
            r"$APPDATA\..\outside",
            r"$CONFIG\..\outside",
            r"~\..\outside",
        ] {
            scope.allowed_paths = vec![bad.into()];
            let err = check(&scope, &chrome_file, Intent::Stat).unwrap_err();
            assert!(err.to_string().contains("path traversal"), "{bad}: {err}");
        }
    }

    #[test]
    fn authorize_wires_cache_and_live_data_dirs_without_leaking_ungranted_siblings() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = tmp.path().join("cfg");
        let cache = tmp.path().join("cache");
        std::fs::create_dir_all(&cfg).unwrap();
        std::fs::create_dir_all(&cache).unwrap();

        let scope = FsScope::new(
            vec![
                "$CACHE/granted".into(),
                "$LOCALAPPDATA/spark-nonexistent-probe".into(),
                "$APPDATA/spark-nonexistent-probe".into(),
            ],
            cfg,
            cache.clone(),
        );

        assert!(
            !fs_stat(&scope, cache.join("granted/item.json"))
                .unwrap()
                .exists
        );
        let cache_err = fs_stat(&scope, cache.join("ungranted/item.json")).unwrap_err();
        assert!(
            cache_err.to_string().contains("outside the allowed scope"),
            "{cache_err}"
        );

        for dir in [dirs::data_local_dir(), dirs::data_dir()]
            .into_iter()
            .flatten()
            .filter(|d| d.exists())
        {
            let probe = dir.join("spark-nonexistent-probe").join("item.json");
            assert!(!fs_stat(&scope, probe).unwrap().exists);
            let err = fs_stat(&scope, dir.join("other-ungranted-probe")).unwrap_err();
            assert!(
                err.to_string().contains("outside the allowed scope"),
                "{err}"
            );
        }
    }
}
