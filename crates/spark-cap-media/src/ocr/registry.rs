//! Selects the highest-priority enabled provider for an operating system.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use spark_plugin_sdk::util::{HostOs, host_os};

use super::OcrProvider;
use super::builtin::{tesseract, vision, winrt};

/// Registered OCR backends plus per-id user overrides.
///
/// `Some(true)` forces a supported provider on, `Some(false)` forces it off, and a missing
/// key falls back to `default_platforms`.
pub struct OcrRegistry {
    providers: Vec<Arc<dyn OcrProvider>>,
    user_overrides: HashMap<String, bool>,
}

impl OcrRegistry {
    pub fn with_builtins() -> Self {
        let mut registry = Self {
            providers: Vec::new(),
            user_overrides: HashMap::new(),
        };
        registry.register(vision());
        registry.register(winrt());
        registry.register(tesseract());
        registry
    }

    pub fn register(&mut self, provider: Arc<dyn OcrProvider>) {
        let id = provider.meta().id.clone();
        self.providers.retain(|existing| existing.meta().id != id);
        self.providers.push(provider);
    }

    pub fn set_user_overrides(&mut self, user_overrides: HashMap<String, bool>) {
        self.user_overrides = user_overrides;
    }

    pub fn user_overrides(&self) -> &HashMap<String, bool> {
        &self.user_overrides
    }

    /// Hard-stops providers that do not list `os` in `supported_platforms`.
    pub fn is_enabled(&self, id: &str, os: HostOs) -> bool {
        let Some(provider) = self.provider(id) else {
            return false;
        };
        let meta = provider.meta();
        if !meta.supported_platforms.contains(&os) {
            return false;
        }
        match self.user_overrides.get(id) {
            Some(true) => true,
            Some(false) => false,
            None => meta.default_platforms.contains(&os),
        }
    }

    pub fn select(&self, os: HostOs) -> Option<Arc<dyn OcrProvider>> {
        self.providers
            .iter()
            .filter(|provider| self.is_enabled(&provider.meta().id, os))
            .max_by_key(|provider| provider.meta().priority)
            .cloned()
    }

    pub fn recognize_file(&self, path: &Path) -> anyhow::Result<String> {
        if let Some(fixture) = spark_core::bdd_fixture::active()
            && let Some(text) = fixture.ocr_text()
        {
            return Ok(text);
        }
        let Some(provider) = self.select(host_os()) else {
            anyhow::bail!("no OCR provider is enabled on this operating system");
        };
        provider.recognize_file(path)
    }

    fn provider(&self, id: &str) -> Option<&Arc<dyn OcrProvider>> {
        self.providers
            .iter()
            .find(|provider| provider.meta().id == id)
    }
}

impl Default for OcrRegistry {
    fn default() -> Self {
        Self::with_builtins()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use spark_plugin_sdk::util::HostOs;

    use super::OcrRegistry;
    use crate::ocr::{OcrProvider, OcrProviderMeta};

    struct FixedOcr {
        meta: OcrProviderMeta,
    }

    impl OcrProvider for FixedOcr {
        fn meta(&self) -> &OcrProviderMeta {
            &self.meta
        }

        fn recognize_file(&self, _path: &Path) -> anyhow::Result<String> {
            Ok(self.meta.id.clone())
        }
    }

    fn id_of(registry: &OcrRegistry, os: HostOs) -> Option<String> {
        registry
            .select(os)
            .map(|provider| provider.meta().id.clone())
    }

    #[test]
    fn per_os_defaults_prefer_native_engines() {
        let registry = OcrRegistry::with_builtins();
        assert_eq!(
            id_of(&registry, HostOs::Macos).as_deref(),
            Some("os-vision")
        );
        assert!(!registry.is_enabled("tesseract", HostOs::Macos));
        assert!(registry.is_enabled("tesseract", HostOs::Linux));
        assert!(registry.is_enabled("tesseract", HostOs::Windows));
        assert_eq!(
            id_of(&registry, HostOs::Linux).as_deref(),
            Some("tesseract")
        );
        assert_eq!(
            id_of(&registry, HostOs::Windows).as_deref(),
            Some("os-winrt")
        );
        assert!(!registry.is_enabled("os-vision", HostOs::Windows));
        assert!(!registry.is_enabled("os-winrt", HostOs::Macos));
        assert_eq!(registry.select(HostOs::Macos).unwrap().meta().priority, 80);
        assert_eq!(registry.select(HostOs::Linux).unwrap().meta().priority, 40);
    }

    #[test]
    fn user_overrides_force_on_off_without_clobbering_a_higher_priority_engine() {
        let mut registry = OcrRegistry::with_builtins();
        let mut overrides = std::collections::HashMap::new();
        overrides.insert("tesseract".to_owned(), true);
        registry.set_user_overrides(overrides);
        assert!(registry.is_enabled("tesseract", HostOs::Macos));
        assert_eq!(
            id_of(&registry, HostOs::Macos).as_deref(),
            Some("os-vision")
        );

        let mut overrides = std::collections::HashMap::new();
        overrides.insert("os-vision".to_owned(), false);
        overrides.insert("tesseract".to_owned(), true);
        overrides.insert("os-winrt".to_owned(), true);
        registry.set_user_overrides(overrides);
        assert!(!registry.is_enabled("os-vision", HostOs::Macos));
        assert!(!registry.is_enabled("os-winrt", HostOs::Macos));
        assert_eq!(
            id_of(&registry, HostOs::Macos).as_deref(),
            Some("tesseract")
        );

        let mut overrides = registry.user_overrides().clone();
        overrides.insert("tesseract".to_owned(), false);
        registry.set_user_overrides(overrides);
        assert!(id_of(&registry, HostOs::Macos).is_none());
        assert!(id_of(&registry, HostOs::Linux).is_none());
        assert_eq!(
            id_of(&registry, HostOs::Windows).as_deref(),
            Some("os-winrt")
        );
    }

    #[test]
    fn missing_override_uses_default_platforms_and_plugins_can_outrank_builtins() {
        let mut registry = OcrRegistry::with_builtins();
        assert!(registry.user_overrides().get("os-vision").is_none());
        assert!(registry.is_enabled("os-vision", HostOs::Macos));

        registry.register(Arc::new(FixedOcr {
            meta: OcrProviderMeta {
                id: "plugin-ocr".to_owned(),
                name: "Plugin OCR".to_owned(),
                supported_platforms: vec![HostOs::Macos, HostOs::Linux, HostOs::Windows],
                default_platforms: vec![HostOs::Macos],
                priority: 100,
            },
        }));
        assert_eq!(
            id_of(&registry, HostOs::Macos).as_deref(),
            Some("plugin-ocr")
        );
        assert_eq!(
            id_of(&registry, HostOs::Linux).as_deref(),
            Some("tesseract")
        );

        let mut overrides = std::collections::HashMap::new();
        overrides.insert("plugin-ocr".to_owned(), false);
        registry.set_user_overrides(overrides);
        assert_eq!(
            id_of(&registry, HostOs::Macos).as_deref(),
            Some("os-vision")
        );

        registry.register(Arc::new(FixedOcr {
            meta: OcrProviderMeta {
                id: "os-vision".to_owned(),
                name: "Replacement".to_owned(),
                supported_platforms: vec![HostOs::Macos],
                default_platforms: vec![HostOs::Macos],
                priority: 5,
            },
        }));
        assert_eq!(registry.select(HostOs::Macos).unwrap().meta().priority, 5);
    }

    #[test]
    fn bdd_fixture_returns_deterministic_ocr_text_including_empty_string() {
        use spark_core::bdd_fixture::{BddFixture, with_test_fixture};

        let registry = OcrRegistry::with_builtins();
        let fixture = BddFixture {
            ocr_text: Some("Deterministic OCR Result".to_owned()),
            ..BddFixture::default()
        };
        with_test_fixture(fixture, || {
            let text = registry.recognize_file(Path::new("virtual.png")).unwrap();
            assert_eq!(text, "Deterministic OCR Result");
        });

        let empty_fixture = BddFixture {
            ocr_text: Some(String::new()),
            ..BddFixture::default()
        };
        with_test_fixture(empty_fixture, || {
            let text = registry.recognize_file(Path::new("virtual.png")).unwrap();
            assert_eq!(text, "");
        });
    }
}
