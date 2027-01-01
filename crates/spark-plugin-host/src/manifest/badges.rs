use super::{
    ContextProviderCapabilityManifest, OcrCapabilityManifest, PluginManifest,
    PreviewCapabilityManifest,
};
use crate::permissions::normalize_caps;

impl PluginManifest {
    pub fn is_enabled_by_default_on(&self, os: &str) -> bool {
        let os = os.trim();
        self.enabled_on.is_empty()
            || self
                .enabled_on
                .iter()
                .any(|item| item.trim().eq_ignore_ascii_case(os))
    }

    pub fn effective_capabilities(&self) -> Vec<String> {
        let mut caps = normalize_caps(&self.permissions.capabilities);
        if !self.permissions.allowed_domains.is_empty() && !caps.iter().any(|cap| cap == "http") {
            caps.push("http".to_string());
        }
        caps.sort();
        caps.dedup();
        caps
    }

    pub fn permission_badges(&self) -> Vec<String> {
        let mut badges = Vec::new();
        for cap in self.effective_capabilities() {
            badges.push(match cap.as_str() {
                "http" => with_detail("http", &self.permissions.allowed_domains),
                "fs:read" | "fs:write" => with_detail(&cap, &self.permissions.allowed_paths),
                "exec" => with_detail("exec", &self.permissions.allowed_commands),
                other => other.to_string(),
            });
        }
        if let Some(preview) = &self.provides.preview {
            badges.push(preview_badge(preview));
        }
        if let Some(ocr) = &self.provides.ocr {
            badges.push(ocr_badge(ocr));
        }
        if let Some(provider) = &self.provides.context_provider {
            badges.push(context_provider_badge(provider));
        }
        badges
    }
}

fn with_detail(name: &str, items: &[String]) -> String {
    if items.is_empty() {
        name.to_string()
    } else {
        format!("{name} ({})", items.join(", "))
    }
}

fn preview_badge(preview: &PreviewCapabilityManifest) -> String {
    let mut targets = preview.filenames.clone();
    targets.extend(
        preview
            .extensions
            .iter()
            .map(|ext| ext.trim().trim_start_matches('.').to_string())
            .filter(|ext| !ext.is_empty()),
    );
    compose_badge("preview", &targets, &preview.platforms)
}

fn ocr_badge(ocr: &OcrCapabilityManifest) -> String {
    compose_badge("ocr", &[], &ocr.platforms)
}

fn context_provider_badge(provider: &ContextProviderCapabilityManifest) -> String {
    compose_badge("context", &provider.badge_targets(), &provider.platforms)
}

fn compose_badge(name: &str, targets: &[String], platforms: &[String]) -> String {
    let platforms = platforms
        .iter()
        .map(|item| item.trim().to_ascii_lowercase())
        .filter(|item| !item.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let targets = targets.join(", ");
    match (targets.is_empty(), platforms.is_empty()) {
        (true, true) => name.to_string(),
        (false, true) => format!("{name} ({targets})"),
        (true, false) => format!("{name} ({platforms})"),
        (false, false) => format!("{name} ({targets} · {platforms})"),
    }
}
