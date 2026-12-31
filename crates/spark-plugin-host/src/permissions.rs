//! Default-deny network policy for data-only plugins.
//!
//! HTTPS is required unless a test explicitly opts into loopback HTTP. Allowlisted domains never
//! override the SSRF blocklist.

use std::net::{Ipv4Addr, Ipv6Addr};

use thiserror::Error;
use url::{Host, Url};

/// Why a plugin HTTP request was rejected before any socket was opened.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PermissionError {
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

/// Manifest allowlist plus the hard SSRF blocklist.
#[derive(Debug, Clone)]
pub struct PermissionGuard {
    allowed_domains: Vec<String>,
    #[cfg(test)]
    allow_insecure_loopback: bool,
}

impl PermissionGuard {
    pub fn new(allowed_domains: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            allowed_domains: allowed_domains.into_iter().map(Into::into).collect(),
            #[cfg(test)]
            allow_insecure_loopback: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn allow_insecure_loopback_for_test(&mut self) {
        self.allow_insecure_loopback = true;
    }

    pub fn check_http_url(&self, raw_url: &str) -> Result<Url, PermissionError> {
        let url = Url::parse(raw_url).map_err(|_| PermissionError::InvalidUrl)?;
        let scheme = url.scheme();
        if scheme != "http" && scheme != "https" {
            return Err(PermissionError::SchemeDenied {
                scheme: scheme.to_string(),
            });
        }
        let host = normalized_host(&url).ok_or(PermissionError::MissingHost)?;
        let insecure_ok = {
            #[cfg(test)]
            {
                self.allow_insecure_loopback && is_loopback(&host) && scheme == "http"
            }
            #[cfg(not(test))]
            {
                false
            }
        };
        if scheme != "https" && !insecure_ok {
            return Err(PermissionError::SchemeDenied {
                scheme: scheme.to_string(),
            });
        }
        if is_ssrf(&host) && !insecure_ok {
            return Err(PermissionError::SsrfBlocked {
                host: display_host(&host),
            });
        }
        if !self.host_allowed(&host) {
            return Err(PermissionError::DomainDenied {
                host: display_host(&host),
            });
        }
        Ok(url)
    }

    fn host_allowed(&self, host: &TargetHost) -> bool {
        self.allowed_domains
            .iter()
            .any(|pattern| pattern_matches(pattern, host))
    }
}

enum TargetHost {
    Name(String),
    Ipv4(Ipv4Addr),
    Ipv6(Ipv6Addr),
}

fn normalized_host(url: &Url) -> Option<TargetHost> {
    match url.host()? {
        Host::Ipv4(ip) => Some(TargetHost::Ipv4(ip)),
        Host::Ipv6(ip) => Some(normalize_ipv6(ip)),
        Host::Domain(domain) => {
            let name = domain.trim_end_matches('.').to_ascii_lowercase();
            if let Some(ip) = obscure_ipv4(&name) {
                Some(TargetHost::Ipv4(ip))
            } else if name.is_empty() {
                None
            } else {
                Some(TargetHost::Name(name))
            }
        }
    }
}

fn normalize_ipv6(ip: Ipv6Addr) -> TargetHost {
    // `to_ipv4()` treats every address with the top 96 bits clear as IPv4-compatible,
    // so `::1` becomes `0.0.0.1` and slips past the loopback check. Only `::ffff:a.b.c.d`
    // collapses onto IPv4. Other compatible forms (`::a.b.c.d`) still collapse, except
    // the real IPv6 specials `::` and `::1`.
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return TargetHost::Ipv4(mapped);
    }
    if !ip.is_loopback()
        && !ip.is_unspecified()
        && let Some(compatible) = ip.to_ipv4()
    {
        return TargetHost::Ipv4(compatible);
    }
    TargetHost::Ipv6(ip)
}

fn obscure_ipv4(host: &str) -> Option<Ipv4Addr> {
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return Some(ip);
    }
    if !host.is_empty() && host.bytes().all(|byte| byte.is_ascii_digit()) {
        return host.parse::<u32>().ok().map(Ipv4Addr::from);
    }
    let hex = host
        .strip_prefix("0x")
        .or_else(|| host.strip_prefix("0X"))?;
    if hex.is_empty() || hex.len() > 8 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(Ipv4Addr::from)
}

fn is_loopback(host: &TargetHost) -> bool {
    match host {
        TargetHost::Ipv4(ip) => ip.is_loopback(),
        TargetHost::Ipv6(ip) => ip.is_loopback(),
        TargetHost::Name(name) => name == "localhost" || name.ends_with(".localhost"),
    }
}

fn is_ssrf(host: &TargetHost) -> bool {
    match host {
        TargetHost::Name(name) => is_loopback(host) || obscure_ipv4(name).is_some_and(ipv4_blocked),
        TargetHost::Ipv4(ip) => ipv4_blocked(*ip),
        TargetHost::Ipv6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
        }
    }
}

fn ipv4_blocked(ip: Ipv4Addr) -> bool {
    ip.is_unspecified() || ip.is_loopback() || ip.is_private() || ip.is_link_local()
}

fn pattern_matches(pattern: &str, host: &TargetHost) -> bool {
    let pattern = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    if pattern.is_empty() {
        return false;
    }
    if let Some(base) = pattern.strip_prefix("*.") {
        let base = base.trim_start_matches('.').trim_end_matches('.');
        if base.is_empty() {
            return false;
        }
        return match host {
            TargetHost::Name(name) => name == base || name.ends_with(&format!(".{base}")),
            _ => false,
        };
    }
    match host {
        TargetHost::Name(name) => name == &pattern,
        TargetHost::Ipv4(ip) => {
            pattern.parse::<Ipv4Addr>().ok().as_ref() == Some(ip) || pattern == ip.to_string()
        }
        TargetHost::Ipv6(ip) => {
            let bare = pattern.trim_matches(|ch| ch == '[' || ch == ']');
            bare.parse::<Ipv6Addr>().ok().as_ref() == Some(ip)
        }
    }
}

fn display_host(host: &TargetHost) -> String {
    match host {
        TargetHost::Name(name) => name.clone(),
        TargetHost::Ipv4(ip) => ip.to_string(),
        TargetHost::Ipv6(ip) => ip.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allow(domains: &[&str]) -> PermissionGuard {
        PermissionGuard::new(domains.iter().copied())
    }

    #[test]
    fn allows_exact_and_wildcard_https_domains() {
        let exact = allow(&["api.github.com"]);
        assert!(
            exact
                .check_http_url("https://api.github.com/search/repositories?q=rust")
                .is_ok()
        );
        assert!(
            exact
                .check_http_url("https://API.GitHub.com./search")
                .is_ok()
        );
        assert!(matches!(
            exact.check_http_url("https://evil.com/"),
            Err(PermissionError::DomainDenied { .. })
        ));
        assert!(
            exact
                .check_http_url("https://api.github.com.evil.com/")
                .is_err()
        );
        assert!(exact.check_http_url("https://notgithub.com/").is_err());

        let wild = allow(&["*.github.com"]);
        assert!(wild.check_http_url("https://api.github.com/x").is_ok());
        assert!(wild.check_http_url("https://github.com/x").is_ok());
        assert!(wild.check_http_url("https://foo.api.github.com/x").is_ok());
        assert!(
            wild.check_http_url("https://github.com.evil.com/x")
                .is_err()
        );
    }

    #[test]
    fn rejects_dangerous_schemes_and_plain_http() {
        let guard = allow(&["api.github.com", "127.0.0.1"]);
        for url in [
            "http://api.github.com/x",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/plain,hi",
            "ftp://api.github.com/x",
        ] {
            assert!(
                matches!(
                    guard.check_http_url(url),
                    Err(PermissionError::SchemeDenied { .. })
                ),
                "{url} -> {:?}",
                guard.check_http_url(url)
            );
        }
        for url in ["not a url", ""] {
            assert!(
                matches!(guard.check_http_url(url), Err(PermissionError::InvalidUrl)),
                "{url} -> {:?}",
                guard.check_http_url(url)
            );
        }
    }

    #[test]
    fn blocks_ssrf_targets_even_when_allowlisted() {
        let guard = allow(&[
            "api.github.com",
            "127.0.0.1",
            "localhost",
            "0.0.0.0",
            "10.1.2.3",
            "172.16.5.5",
            "192.168.1.9",
            "169.254.169.254",
            "::1",
            "::",
            "fc00::1",
            "fe80::1",
        ]);
        for url in [
            "https://127.0.0.1/",
            "https://127.0.0.2/",
            "https://localhost/",
            "https://foo.localhost/a",
            "https://0.0.0.0/",
            "https://10.1.2.3/",
            "https://172.16.5.5/x",
            "https://192.168.1.9/",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/",
            "https://[::]/",
            "https://[fc00::1]/",
            "https://[fd12:3456::1]/",
            "https://[fe80::1]/",
            "https://[::ffff:127.0.0.1]/",
            "https://[::ffff:10.0.0.1]/",
            "https://[::ffff:169.254.169.254]/",
            "https://[::7f00:1]/",
            "https://[::a00:1]/",
            "https://[::a9fe:a9fe]/",
            "https://2130706433/",
            "https://0x7f000001/",
        ] {
            assert!(
                matches!(
                    guard.check_http_url(url),
                    Err(PermissionError::SsrfBlocked { .. })
                ),
                "{url} -> {:?}",
                guard.check_http_url(url)
            );
        }
    }

    #[test]
    fn empty_allowlist_denies_public_https() {
        let guard = allow(&[]);
        assert!(matches!(
            guard.check_http_url("https://example.com/"),
            Err(PermissionError::DomainDenied { .. })
        ));
        let public_ip = allow(&["1.1.1.1"]);
        assert!(
            public_ip
                .check_http_url("https://1.1.1.1/dns-query")
                .is_ok()
        );
        assert!(public_ip.check_http_url("https://1.0.0.1/").is_err());
    }

    #[test]
    fn test_helper_allows_only_loopback_http() {
        let mut guard = allow(&["127.0.0.1", "localhost", "api.github.com"]);
        guard.allow_insecure_loopback_for_test();
        assert!(guard.check_http_url("http://127.0.0.1:8080/v1").is_ok());
        assert!(guard.check_http_url("http://localhost:9/").is_ok());
        assert!(guard.check_http_url("http://api.github.com/").is_err());
        assert!(guard.check_http_url("http://10.0.0.1/").is_err());
        assert!(matches!(
            guard.check_http_url("https://127.0.0.1/"),
            Err(PermissionError::SsrfBlocked { .. })
        ));
        assert!(matches!(
            guard.check_http_url("file:///etc/passwd"),
            Err(PermissionError::SchemeDenied { .. })
        ));

        let mut unlisted = allow(&["api.github.com"]);
        unlisted.allow_insecure_loopback_for_test();
        assert!(matches!(
            unlisted.check_http_url("http://127.0.0.1/"),
            Err(PermissionError::DomainDenied { .. })
        ));
    }
}
