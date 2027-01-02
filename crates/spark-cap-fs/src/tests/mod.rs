use std::path::Path;

use crate::FsScope;

mod hardening;
mod io;
mod scope;
mod sqlite;

fn sandbox(root: &Path) -> FsScope {
    let config = root.join("config");
    let cache = root.join("cache");
    let desktop = root.join("desktop");
    let home = root.join("home");
    for path in [&config, &cache, &desktop, &home] {
        std::fs::create_dir_all(path).unwrap();
    }
    FsScope {
        allowed_paths: Vec::new(),
        active_files: Vec::new(),
        active_dir: None,
        config_dir: config,
        cache_dir: cache,
        desktop_dir: Some(desktop),
        home_dir: Some(home),
    }
}
