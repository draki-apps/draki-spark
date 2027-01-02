use std::path::{Component, Path, PathBuf};

pub(super) fn resolve_wasm_path(manifest_path: &Path, entry: &str) -> PathBuf {
    let sanitized: PathBuf = Path::new(entry)
        .components()
        .filter(|comp| matches!(comp, Component::Normal(_)))
        .collect();
    let entry_path = if sanitized.as_os_str().is_empty() {
        PathBuf::from("plugin.wasm")
    } else {
        sanitized
    };
    let base = manifest_path.parent().unwrap_or(Path::new("."));
    let candidates = [
        base.join(&entry_path),
        wasm_target(base, "release", &entry_path),
        wasm_target(base, "debug", &entry_path),
        base.parent()
            .map(|parent| wasm_target(parent, "release", &entry_path))
            .unwrap_or_default(),
        base.parent()
            .map(|parent| wasm_target(parent, "debug", &entry_path))
            .unwrap_or_default(),
    ];
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| base.join(entry_path))
}

fn wasm_target(base: &Path, profile: &str, entry: &Path) -> PathBuf {
    base.join("target")
        .join("wasm32-wasip2")
        .join(profile)
        .join(entry)
}
