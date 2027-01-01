use serde::{Deserialize, Serialize};

/// One child row inside a folder preview pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewDirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub meta: String,
}

/// Bounded preview payload for a file or directory listing.
///
/// Defined in this crate (only `std` + `serde`) so `spark-core` can re-export it
/// later without a dependency cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilePreview {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub language: String,
    pub summary: String,
    pub markdown: String,
    pub entries: Vec<PreviewDirEntry>,
    pub truncated: bool,
    /// Original raster path, or a cached PNG thumbnail for GPUI.
    #[serde(default)]
    pub image_path: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    /// 1-based PDF page. `0` for every other preview kind.
    #[serde(default)]
    pub page: u32,
    /// PDF page count. `0` for every other preview kind.
    #[serde(default)]
    pub page_count: u32,
    /// Video or audio duration in milliseconds. `0` when unknown.
    #[serde(default)]
    pub duration_ms: u64,
}
