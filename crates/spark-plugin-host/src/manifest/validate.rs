//! Bounds and structural validation for static plugin manifests.

use std::net::Ipv6Addr;
use std::path::{Component, Path};

use super::{GlobalMatchManifest, PluginManifest};

pub const MAX_PLUGIN_ID_LEN: usize = 64;
pub const MAX_NAME_LEN: usize = 128;
pub const MAX_VERSION_LEN: usize = 64;
pub const MAX_DESCRIPTION_LEN: usize = 1_024;
pub const MAX_ICON_KEY_LEN: usize = 64;
pub const MAX_ACCENT_HEX_LEN: usize = 32;
pub const MAX_PLACEHOLDER_LEN: usize = 256;
pub const MAX_DEBOUNCE_MS: u64 = 10_000;
pub const MAX_ENTRY_LEN: usize = 256;
pub const MAX_TRIGGER_LEN: usize = 32;
pub const MAX_ALIASES: usize = 16;
pub const MAX_PLATFORMS: usize = 16;
pub const MAX_OS_PERMISSIONS: usize = 16;
pub const MAX_CAPABILITIES: usize = 32;
pub const MAX_CAPABILITY_LEN: usize = 64;
pub const MAX_ALLOWED_PATHS: usize = 64;
pub const MAX_ALLOWED_PATH_LEN: usize = 512;
pub const MAX_ALLOWED_DOMAINS: usize = 64;
pub const MAX_ALLOWED_DOMAIN_LEN: usize = 253;
pub const MAX_ALLOWED_COMMANDS: usize = 64;
pub const MAX_ALLOWED_COMMAND_LEN: usize = 128;
pub const MAX_GLOBAL_MATCH_RULES: usize = 128;
pub const MAX_CONTEXT_ACTIONS: usize = 64;
pub const MAX_PLUGIN_MEMORY_MB: u64 = 1_024;

impl PluginManifest {
    /// Enforces identifier, metadata, trigger, alias, memory, path, host, and command bounds.
    pub fn validate(&self) -> Result<(), String> {
        validate_plugin_id(&self.id)?;
        validate_inline_field("name", &self.name, true, MAX_NAME_LEN)?;
        validate_inline_field("version", &self.version, true, MAX_VERSION_LEN)?;
        if self.description.len() > MAX_DESCRIPTION_LEN || self.description.contains('\0') {
            return Err(format!(
                "description exceeds {MAX_DESCRIPTION_LEN} bytes or contains NUL"
            ));
        }
        validate_inline_field("icon_key", &self.icon_key, true, MAX_ICON_KEY_LEN)?;
        validate_inline_field("accent_hex", &self.accent_hex, true, MAX_ACCENT_HEX_LEN)?;
        validate_inline_field("placeholder", &self.placeholder, false, MAX_PLACEHOLDER_LEN)?;
        if self.debounce_ms > MAX_DEBOUNCE_MS {
            return Err(format!("debounce_ms exceeds {MAX_DEBOUNCE_MS} ms"));
        }
        validate_entry(&self.entry)?;
        validate_trigger("trigger", &self.trigger)?;
        if self.aliases.len() > MAX_ALIASES {
            return Err(format!("aliases count exceeds {MAX_ALIASES}"));
        }
        for alias in &self.aliases {
            validate_trigger("alias", alias)?;
        }
        validate_token_list(
            "enabled_on",
            &self.enabled_on,
            MAX_PLATFORMS,
            MAX_CAPABILITY_LEN,
        )?;
        if self.permissions.max_memory_mb > MAX_PLUGIN_MEMORY_MB {
            return Err(format!(
                "max_memory_mb exceeds {MAX_PLUGIN_MEMORY_MB} MiB limit"
            ));
        }
        validate_token_list(
            "capabilities",
            &self.permissions.capabilities,
            MAX_CAPABILITIES,
            MAX_CAPABILITY_LEN,
        )?;
        validate_token_list(
            "os_permissions",
            &self.permissions.os_permissions,
            MAX_OS_PERMISSIONS,
            MAX_CAPABILITY_LEN,
        )?;
        validate_token_list(
            "optional_os_permissions",
            &self.permissions.optional_os_permissions,
            MAX_OS_PERMISSIONS,
            MAX_CAPABILITY_LEN,
        )?;
        validate_allowed_paths(&self.permissions.allowed_paths)?;
        validate_allowed_domains(&self.permissions.allowed_domains)?;
        validate_allowed_commands(&self.permissions.allowed_commands)?;
        if let Some(matcher) = &self.global_match {
            validate_global_match(matcher)?;
        }
        if self.provides.context_actions.len() > MAX_CONTEXT_ACTIONS {
            return Err(format!(
                "context_actions count exceeds {MAX_CONTEXT_ACTIONS}"
            ));
        }
        Ok(())
    }
}

fn validate_inline_field(
    field: &str,
    raw: &str,
    require_non_empty: bool,
    max_len: usize,
) -> Result<(), String> {
    let trimmed = raw.trim();
    if require_non_empty && trimmed.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    if raw.len() > max_len {
        return Err(format!("{field} exceeds {max_len} bytes"));
    }
    if raw.chars().any(char::is_control) {
        return Err(format!("{field} must not contain control characters"));
    }
    Ok(())
}

fn validate_token_list(
    field: &str,
    items: &[String],
    max_items: usize,
    max_item_len: usize,
) -> Result<(), String> {
    if items.len() > max_items {
        return Err(format!("{field} count exceeds {max_items}"));
    }
    for item in items {
        let trimmed = item.trim();
        if trimmed.is_empty()
            || trimmed.len() > max_item_len
            || trimmed.chars().any(char::is_control)
        {
            return Err(format!("invalid {field} entry"));
        }
    }
    Ok(())
}

fn validate_global_match(matcher: &GlobalMatchManifest) -> Result<(), String> {
    if matcher.require_context.len() > MAX_PLATFORMS {
        return Err(format!(
            "global_match.require_context count exceeds {MAX_PLATFORMS}"
        ));
    }
    for (label, list) in [
        ("prefixes", &matcher.prefixes),
        ("keywords", &matcher.keywords),
        ("exact_keywords", &matcher.exact_keywords),
        ("extensions", &matcher.extensions),
    ] {
        if list.len() > MAX_GLOBAL_MATCH_RULES {
            return Err(format!(
                "global_match.{label} count exceeds {MAX_GLOBAL_MATCH_RULES}"
            ));
        }
    }
    if matcher.hex_lengths.len() > MAX_GLOBAL_MATCH_RULES {
        return Err(format!(
            "global_match.hex_lengths count exceeds {MAX_GLOBAL_MATCH_RULES}"
        ));
    }
    Ok(())
}

fn validate_plugin_id(raw: &str) -> Result<(), String> {
    let id = raw.trim();
    if id.is_empty() || id != raw {
        return Err("plugin id must be non-empty without surrounding whitespace".to_string());
    }
    if id.len() > MAX_PLUGIN_ID_LEN {
        return Err(format!("plugin id exceeds {MAX_PLUGIN_ID_LEN} bytes"));
    }
    if id.trim_matches('.').is_empty() {
        return Err("plugin id must not consist solely of dots".to_string());
    }
    if !id
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
    {
        return Err(format!("plugin id `{id}` contains invalid characters"));
    }
    Ok(())
}

fn validate_entry(raw: &str) -> Result<(), String> {
    let entry = raw.trim();
    if entry.is_empty() {
        return Err("entry path is empty".to_string());
    }
    if entry.len() > MAX_ENTRY_LEN {
        return Err(format!("entry path exceeds {MAX_ENTRY_LEN} bytes"));
    }
    if entry.chars().any(char::is_control) || entry.contains('\\') {
        return Err("entry path contains control characters or backslashes".to_string());
    }
    let path = Path::new(entry);
    if path.is_absolute()
        || path.components().any(|comp| {
            matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err("entry path must stay relative without `..` traversal".to_string());
    }
    Ok(())
}

fn validate_trigger(kind: &str, raw: &str) -> Result<(), String> {
    let trigger = raw.trim();
    if trigger.is_empty() {
        return Err(format!("{kind} must not be empty"));
    }
    if trigger.len() > MAX_TRIGGER_LEN {
        return Err(format!(
            "{kind} `{trigger}` exceeds {MAX_TRIGGER_LEN} bytes"
        ));
    }
    if trigger
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(format!(
            "{kind} `{trigger}` must not contain whitespace or control characters"
        ));
    }
    Ok(())
}

fn validate_allowed_paths(paths: &[String]) -> Result<(), String> {
    if paths.len() > MAX_ALLOWED_PATHS {
        return Err(format!("allowed_paths count exceeds {MAX_ALLOWED_PATHS}"));
    }
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("allowed_paths must not contain empty entries".to_string());
        }
        if trimmed.len() > MAX_ALLOWED_PATH_LEN {
            return Err(format!(
                "allowed_paths entry exceeds {MAX_ALLOWED_PATH_LEN} bytes"
            ));
        }
        if trimmed.chars().any(char::is_control) {
            return Err("allowed_paths entry contains control characters".to_string());
        }
        if Path::new(trimmed)
            .components()
            .any(|comp| matches!(comp, Component::ParentDir))
        {
            return Err("allowed_paths entry must not contain `..` traversal".to_string());
        }
    }
    Ok(())
}

fn validate_allowed_domains(domains: &[String]) -> Result<(), String> {
    if domains.len() > MAX_ALLOWED_DOMAINS {
        return Err(format!(
            "allowed_domains count exceeds {MAX_ALLOWED_DOMAINS}"
        ));
    }
    for raw in domains {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("allowed_domains must not contain empty entries".to_string());
        }
        if trimmed.len() > MAX_ALLOWED_DOMAIN_LEN {
            return Err(format!(
                "allowed_domains entry exceeds {MAX_ALLOWED_DOMAIN_LEN} bytes"
            ));
        }
        if trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
            || trimmed.contains("://")
            || trimmed.contains(['/', '?', '#', '@'])
        {
            return Err(format!(
                "allowed_domains entry `{trimmed}` is not a bare host"
            ));
        }
        if trimmed.contains(':') {
            let bare_ipv6 = trimmed
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
                .unwrap_or(trimmed);
            if bare_ipv6.parse::<Ipv6Addr>().is_err() {
                return Err(format!(
                    "allowed_domains entry `{trimmed}` must not include a port or invalid IPv6"
                ));
            }
        }
    }
    Ok(())
}

fn validate_allowed_commands(commands: &[String]) -> Result<(), String> {
    if commands.len() > MAX_ALLOWED_COMMANDS {
        return Err(format!(
            "allowed_commands count exceeds {MAX_ALLOWED_COMMANDS}"
        ));
    }
    for raw in commands {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.len() > MAX_ALLOWED_COMMAND_LEN
            || trimmed.chars().any(char::is_control)
            || trimmed.contains(['/', '\\'])
            || trimmed.trim_matches('.').is_empty()
        {
            return Err(format!("invalid allowed_commands entry `{trimmed}`"));
        }
    }
    Ok(())
}
