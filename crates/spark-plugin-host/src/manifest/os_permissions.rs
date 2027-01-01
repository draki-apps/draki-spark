//! macOS TCC permissions inferred from capabilities and path grants.
//!
//! Automation stays optional: TCC cannot tell whether a binary will prompt until it runs.
//! Explicit `os_permissions` are required. Required ids are removed from the optional list.

use super::PluginManifest;

impl PluginManifest {
    /// `(required, optional)` permission ids, sorted and de-duplicated.
    pub fn effective_os_permissions(&self) -> (Vec<String>, Vec<String>) {
        let caps = self.effective_capabilities();
        let mut required = Vec::new();
        let mut optional = Vec::new();
        if caps
            .iter()
            .any(|cap| cap == "ax:read" || cap == "ax:control")
        {
            push_unique(&mut required, "accessibility");
        }
        if caps.iter().any(|cap| cap == "media:capture") {
            push_unique(&mut required, "screen_recording");
        }
        if caps
            .iter()
            .any(|cap| cap == "browser:read" || cap == "browser:control")
        {
            push_unique(&mut optional, "automation");
        }
        if self
            .permissions
            .allowed_paths
            .iter()
            .any(|path| path.to_ascii_lowercase().contains("safari"))
        {
            push_unique(&mut optional, "full_disk_access");
        }
        for item in &self.permissions.os_permissions {
            push_unique(&mut required, item);
        }
        for item in &self.permissions.optional_os_permissions {
            push_unique(&mut optional, item);
        }
        optional.retain(|item| {
            !required
                .iter()
                .any(|required| required.eq_ignore_ascii_case(item))
        });
        required.sort();
        optional.sort();
        (required, optional)
    }
}

fn push_unique(out: &mut Vec<String>, raw: &str) {
    let value = raw.trim().to_ascii_lowercase();
    if value.is_empty() || out.iter().any(|existing| existing == &value) {
        return;
    }
    out.push(value);
}
