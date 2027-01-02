//! OCR provider registry.
//!
//! Built-in engines keep their operating-system defaults. A user override forces a
//! provider on or off; a missing override falls back to `default_platforms`.

mod builtin;
mod capture;
mod registry;
mod tesseract;
mod winrt;

use std::path::Path;

use serde::Serialize;
use serde::ser::SerializeStruct;
use spark_plugin_sdk::util::HostOs;

pub use capture::capture_screen_region_png;
pub use registry::OcrRegistry;
pub use spark_core::ocr::{ocr_backend_available, png_dimensions, read_clipboard_png};

/// Describes where a provider is allowed to run and how it ranks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrProviderMeta {
    pub id: String,
    pub name: String,
    pub supported_platforms: Vec<HostOs>,
    pub default_platforms: Vec<HostOs>,
    pub priority: i32,
}

impl Serialize for OcrProviderMeta {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut state = serializer.serialize_struct("OcrProviderMeta", 5)?;
        state.serialize_field("id", &self.id)?;
        state.serialize_field("name", &self.name)?;
        state.serialize_field(
            "supported_platforms",
            &platform_names(&self.supported_platforms),
        )?;
        state.serialize_field(
            "default_platforms",
            &platform_names(&self.default_platforms),
        )?;
        state.serialize_field("priority", &self.priority)?;
        state.end()
    }
}

fn platform_names(platforms: &[HostOs]) -> Vec<&'static str> {
    platforms
        .iter()
        .map(|os| match os {
            HostOs::Macos => "macos",
            HostOs::Linux => "linux",
            HostOs::Windows => "windows",
        })
        .collect()
}

/// One OCR backend. Implementations must not launch a shell.
pub trait OcrProvider: Send + Sync {
    fn meta(&self) -> &OcrProviderMeta;
    fn recognize_file(&self, path: &Path) -> anyhow::Result<String>;
}
