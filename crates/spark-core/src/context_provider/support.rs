use std::fs;
use std::path::{Path, PathBuf};

use super::FrontmostAppRef;

pub(super) struct TempTree(PathBuf);

impl TempTree {
    pub(super) fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "spark-context-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn app_ref(bundle: Option<&str>, name: Option<&str>) -> FrontmostAppRef {
    FrontmostAppRef {
        pid: Some(42),
        bundle_id: bundle.map(str::to_string),
        name: name.map(str::to_string),
    }
}

pub(super) fn finder_app() -> FrontmostAppRef {
    app_ref(Some("com.apple.finder"), Some("Finder"))
}
