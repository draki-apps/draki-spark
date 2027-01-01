//! `[provides.context_provider]`: which frontmost apps a plugin resolves file/dir context for.
//!
//! Matching is purely static so a summon over an unclaimed app never wakes Wasm.

use serde::Deserialize;

fn default_context_priority() -> i32 {
    70
}

/// Frontmost-app context provider contributed by a plugin.
///
/// An app matches when the platform is allowed (`platforms` empty = every OS) and its bundle id
/// is listed in `bundles`, starts with one of `bundle_prefixes`, or its name is in `app_names`.
/// Every comparison is ASCII case-insensitive. With all three target lists empty the provider
/// claims nothing, so a plugin can never wake on every summon by accident.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ContextProviderCapabilityManifest {
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub bundles: Vec<String>,
    #[serde(default)]
    pub bundle_prefixes: Vec<String>,
    #[serde(default)]
    pub app_names: Vec<String>,
    /// Higher runs first.
    #[serde(default = "default_context_priority")]
    pub priority: i32,
}

impl Default for ContextProviderCapabilityManifest {
    fn default() -> Self {
        Self {
            platforms: Vec::new(),
            bundles: Vec::new(),
            bundle_prefixes: Vec::new(),
            app_names: Vec::new(),
            priority: default_context_priority(),
        }
    }
}

impl ContextProviderCapabilityManifest {
    /// True when `os` is allowed and the app is claimed by bundle id, prefix, or name.
    pub fn matches(&self, os: &str, bundle_id: Option<&str>, app_name: Option<&str>) -> bool {
        self.supports_os(os) && self.claims_app(bundle_id, app_name)
    }

    pub fn supports_os(&self, os: &str) -> bool {
        let os = canonical_os(os);
        self.platforms.is_empty()
            || self
                .platforms
                .iter()
                .any(|platform| canonical_os(platform) == os)
    }

    fn claims_app(&self, bundle_id: Option<&str>, app_name: Option<&str>) -> bool {
        let bundle = bundle_id.map(str::trim).filter(|value| !value.is_empty());
        let name = app_name.map(str::trim).filter(|value| !value.is_empty());
        if let Some(bundle) = bundle {
            if self
                .bundles
                .iter()
                .any(|item| item.trim().eq_ignore_ascii_case(bundle))
            {
                return true;
            }
            let lowered = bundle.to_ascii_lowercase();
            if self.bundle_prefixes.iter().any(|prefix| {
                let prefix = prefix.trim().to_ascii_lowercase();
                !prefix.is_empty() && lowered.starts_with(&prefix)
            }) {
                return true;
            }
        }
        name.is_some_and(|name| {
            self.app_names
                .iter()
                .any(|item| item.trim().eq_ignore_ascii_case(name))
        })
    }

    /// Short target summary for badges, e.g. `Ghostty, iTerm2 +8`.
    pub(super) fn badge_targets(&self) -> Vec<String> {
        const SHOWN: usize = 3;
        let mut names: Vec<String> = self
            .app_names
            .iter()
            .map(|item| item.trim().to_string())
            .filter(|item| !item.is_empty())
            .collect();
        if names.is_empty() {
            names = self
                .bundles
                .iter()
                .chain(self.bundle_prefixes.iter())
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect();
        }
        if names.len() <= SHOWN {
            return names;
        }
        let extra = names.len() - SHOWN;
        let mut shown: Vec<String> = names.into_iter().take(SHOWN).collect();
        if let Some(last) = shown.last_mut() {
            last.push_str(&format!(" +{extra}"));
        }
        shown
    }
}

fn canonical_os(name: &str) -> String {
    match name.trim().to_ascii_lowercase().as_str() {
        "mac" | "darwin" | "macos" => "macos".to_string(),
        "win32" | "windows" => "windows".to_string(),
        other => other.to_string(),
    }
}
