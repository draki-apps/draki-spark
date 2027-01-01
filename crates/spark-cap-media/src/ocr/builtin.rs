//! Built-in operating-system OCR providers.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use spark_plugin_sdk::util::HostOs;

use super::tesseract::recognize_tesseract;
use super::winrt::recognize_winrt;
use super::{OcrProvider, OcrProviderMeta};

pub(super) fn vision() -> Arc<dyn OcrProvider> {
    Arc::new(VisionOcr)
}

pub(super) fn winrt() -> Arc<dyn OcrProvider> {
    Arc::new(WinRtOcr)
}

pub(super) fn tesseract() -> Arc<dyn OcrProvider> {
    Arc::new(TesseractOcr)
}

struct VisionOcr;

impl OcrProvider for VisionOcr {
    fn meta(&self) -> &OcrProviderMeta {
        static META: OnceLock<OcrProviderMeta> = OnceLock::new();
        META.get_or_init(|| OcrProviderMeta {
            id: "os-vision".to_owned(),
            name: "Apple Vision".to_owned(),
            supported_platforms: vec![HostOs::Macos],
            default_platforms: vec![HostOs::Macos],
            priority: 80,
        })
    }

    fn recognize_file(&self, path: &Path) -> anyhow::Result<String> {
        if let Some(text) = fixture_ocr_text() {
            return Ok(text);
        }
        #[cfg(target_os = "macos")]
        {
            spark_core::ocr::recognize_text_from_image(path)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = path;
            anyhow::bail!("Apple Vision OCR is only available on macOS");
        }
    }
}

struct WinRtOcr;

impl OcrProvider for WinRtOcr {
    fn meta(&self) -> &OcrProviderMeta {
        static META: OnceLock<OcrProviderMeta> = OnceLock::new();
        META.get_or_init(|| OcrProviderMeta {
            id: "os-winrt".to_owned(),
            name: "Windows OCR".to_owned(),
            supported_platforms: vec![HostOs::Windows],
            default_platforms: vec![HostOs::Windows],
            priority: 80,
        })
    }

    fn recognize_file(&self, path: &Path) -> anyhow::Result<String> {
        if let Some(text) = fixture_ocr_text() {
            return Ok(text);
        }
        recognize_winrt(path)
    }
}

struct TesseractOcr;

impl OcrProvider for TesseractOcr {
    fn meta(&self) -> &OcrProviderMeta {
        static META: OnceLock<OcrProviderMeta> = OnceLock::new();
        META.get_or_init(|| OcrProviderMeta {
            id: "tesseract".to_owned(),
            name: "Tesseract".to_owned(),
            supported_platforms: vec![HostOs::Macos, HostOs::Linux, HostOs::Windows],
            default_platforms: vec![HostOs::Linux, HostOs::Windows],
            priority: 40,
        })
    }

    fn recognize_file(&self, path: &Path) -> anyhow::Result<String> {
        if let Some(text) = fixture_ocr_text() {
            return Ok(text);
        }
        recognize_tesseract(path)
    }
}

fn fixture_ocr_text() -> Option<String> {
    spark_core::bdd_fixture::active().and_then(|fixture| fixture.ocr_text())
}
