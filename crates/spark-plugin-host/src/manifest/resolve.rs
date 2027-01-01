use std::path::{Path, PathBuf};

pub(super) fn resolve_wasm_path(manifest_path: &Path, entry: &str) -> PathBuf {
    let entry_path = PathBuf::from(entry);
    if entry_path.is_absolute() {
        return entry_path;
    }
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
