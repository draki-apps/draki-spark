//! Default-deny capability policy for data-only plugins.
//!
//! Remote requests strictly require HTTPS and enforce the SSRF/cloud-metadata blocklist.
//! Loopback (`localhost`, `127.0.0.1`, `[::1]`) is permitted only when explicitly declared in the
//! plugin's `allowed_domains` (never via wildcard `*`).

mod matchhost;

use std::path::{Path, PathBuf};

use serde::Deserialize;
use thiserror::Error;
use url::Url;

use matchhost::{
    display_host, is_canonical_loopback, is_explicit_loopback_pattern, is_ssrf, normalized_host,
    pattern_matches,
};
pub(crate) use matchhost::{is_blocked_ip, is_localhost_domain};

const MAX_HTTP_URL_LEN: usize = 8_192;

fn default_memory_mb() -> u64 {
    64
}

/// Capabilities and path/command/domain allowlists declared by a plugin.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct PluginPermissions {
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub allowed_domains: Vec<String>,
    #[serde(default)]
    pub allowed_commands: Vec<String>,
    #[serde(default)]
    pub allowed_paths: Vec<String>,
    #[serde(default)]
    pub os_permissions: Vec<String>,
    #[serde(default)]
    pub optional_os_permissions: Vec<String>,
    #[serde(default = "default_memory_mb")]
    pub max_memory_mb: u64,
}

impl Default for PluginPermissions {
    fn default() -> Self {
        Self {
            capabilities: Vec::new(),
            allowed_domains: Vec::new(),
            allowed_commands: Vec::new(),
            allowed_paths: Vec::new(),
            os_permissions: Vec::new(),
            optional_os_permissions: Vec::new(),
            max_memory_mb: default_memory_mb(),
        }
    }
}

/// Why a plugin host call was rejected before any privileged operation ran.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PermissionError {
    #[error("capability `{capability}` is not granted")]
    CapabilityDenied { capability: String },
    #[error("url is invalid")]
    InvalidUrl,
    #[error("url is missing a host")]
    MissingHost,
    #[error("scheme `{scheme}` is not allowed")]
    SchemeDenied { scheme: String },
    #[error("domain `{host}` is not allowlisted")]
    DomainDenied { host: String },
    #[error("blocked ssrf target `{host}`")]
    SsrfBlocked { host: String },
}

#[derive(Debug, Clone)]
pub(crate) struct CheckedHttpUrl {
    pub url: Url,
    pub is_loopback: bool,
}

/// Manifest allowlist plus the hard SSRF and cloud-metadata blocklist.
#[derive(Debug, Clone)]
pub struct PermissionGuard {
    capabilities: Vec<String>,
    allowed_domains: Vec<String>,
    allowed_commands: Vec<String>,
    allowed_paths: Vec<String>,
}

impl PermissionGuard {
    /// Backwards-compatible constructor. Domain allowlists still imply the `http` capability so
    /// existing callers keep the same SSRF and domain errors.
    pub fn new(allowed_domains: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            capabilities: vec!["http".to_string()],
            allowed_domains: allowed_domains.into_iter().map(Into::into).collect(),
            allowed_commands: Vec::new(),
            allowed_paths: Vec::new(),
        }
    }

    pub fn from_manifest(permissions: &PluginPermissions) -> Self {
        let mut capabilities = normalize_caps(&permissions.capabilities);
        if !permissions.allowed_domains.is_empty() && !capabilities.iter().any(|cap| cap == "http")
        {
            capabilities.push("http".to_string());
        }
        capabilities.sort();
        capabilities.dedup();
        Self {
            capabilities,
            allowed_domains: permissions.allowed_domains.clone(),
            allowed_commands: permissions.allowed_commands.clone(),
            allowed_paths: permissions.allowed_paths.clone(),
        }
    }

    pub fn require_capability(&self, cap: &str) -> Result<(), PermissionError> {
        let cap = cap.trim();
        if self
            .capabilities
            .iter()
            .any(|granted| granted.eq_ignore_ascii_case(cap))
        {
            Ok(())
        } else {
            Err(PermissionError::CapabilityDenied {
                capability: cap.to_ascii_lowercase(),
            })
        }
    }

    pub fn check_http_url(&self, raw_url: &str) -> Result<Url, PermissionError> {
        self.check_http_target(raw_url).map(|checked| checked.url)
    }

    pub(crate) fn check_http_target(
        &self,
        raw_url: &str,
    ) -> Result<CheckedHttpUrl, PermissionError> {
        if raw_url.is_empty()
            || raw_url.len() > MAX_HTTP_URL_LEN
            || raw_url.chars().any(char::is_control)
        {
            return Err(PermissionError::InvalidUrl);
        }
        let url = Url::parse(raw_url).map_err(|_| PermissionError::InvalidUrl)?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(PermissionError::InvalidUrl);
        }
        let scheme = url.scheme();
        if scheme != "http" && scheme != "https" {
            return Err(PermissionError::SchemeDenied {
                scheme: scheme.to_string(),
            });
        }
        let host = normalized_host(&url).ok_or(PermissionError::MissingHost)?;
        let loopback_ok =
            is_canonical_loopback(raw_url, &host) && self.explicit_loopback_allowed(&host);
        if scheme != "https" && !loopback_ok {
            return Err(PermissionError::SchemeDenied {
                scheme: scheme.to_string(),
            });
        }
        if is_ssrf(&host) && !loopback_ok {
            return Err(PermissionError::SsrfBlocked {
                host: display_host(&host),
            });
        }
        self.require_capability("http")?;
        if !loopback_ok && !self.host_allowed(&host) {
            return Err(PermissionError::DomainDenied {
                host: display_host(&host),
            });
        }
        Ok(CheckedHttpUrl {
            url,
            is_loopback: loopback_ok,
        })
    }

    pub fn build_fs_scope(
        &self,
        active_dir: Option<&Path>,
        selected_files: &[PathBuf],
        config_dir: &Path,
        cache_dir: &Path,
    ) -> spark_cap_fs::FsScope {
        let mut scope = spark_cap_fs::FsScope::new(
            self.allowed_paths.clone(),
            config_dir.to_path_buf(),
            cache_dir.to_path_buf(),
        );
        scope.active_dir = active_dir.map(Path::to_path_buf);
        scope.active_files = selected_files.to_vec();
        if let Some(home) = spark_core::bdd_fixture::active().and_then(|fixture| fixture.home_dir())
        {
            scope.home_dir = Some(home);
        }
        scope
    }

    pub fn exec_policy(&self) -> spark_cap_exec::ExecPolicy {
        spark_cap_exec::ExecPolicy::new(self.allowed_commands.iter().cloned())
    }

    fn host_allowed(&self, host: &matchhost::TargetHost) -> bool {
        self.allowed_domains
            .iter()
            .any(|pattern| pattern_matches(pattern, host))
    }

    fn explicit_loopback_allowed(&self, host: &matchhost::TargetHost) -> bool {
        self.allowed_domains
            .iter()
            .any(|pattern| is_explicit_loopback_pattern(pattern) && pattern_matches(pattern, host))
    }
}

pub(crate) fn normalize_caps(capabilities: &[String]) -> Vec<String> {
    let mut caps: Vec<String> = capabilities
        .iter()
        .map(|cap| cap.trim().to_ascii_lowercase())
        .filter(|cap| !cap.is_empty())
        .collect();
    caps.sort();
    caps.dedup();
    caps
}

#[cfg(test)]
mod tests;
