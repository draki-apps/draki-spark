use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TargetHost {
    Name(String),
    Ipv4(Ipv4Addr),
    Ipv6(Ipv6Addr),
}

pub(super) fn normalized_host(url: &Url) -> Option<TargetHost> {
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
    if let Some(hex) = host.strip_prefix("0x").or_else(|| host.strip_prefix("0X"))
        && !hex.is_empty()
        && hex.len() <= 8
        && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return u32::from_str_radix(hex, 16).ok().map(Ipv4Addr::from);
    }
    parse_dotted_radix_ipv4(host)
}

fn parse_dotted_radix_ipv4(host: &str) -> Option<Ipv4Addr> {
    if !host.contains('.') {
        return None;
    }
    let mut octets = [0u8; 4];
    let mut count = 0usize;
    for part in host.split('.') {
        if part.is_empty() || count >= 4 {
            return None;
        }
        let value = if let Some(hex) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
            u8::from_str_radix(hex, 16).ok()?
        } else if part.len() > 1
            && part.starts_with('0')
            && part.bytes().all(|b| (b'0'..=b'7').contains(&b))
        {
            u8::from_str_radix(part, 8).ok()?
        } else {
            part.parse::<u8>().ok()?
        };
        octets[count] = value;
        count += 1;
    }
    (count == 4).then(|| Ipv4Addr::from(octets))
}

pub(super) fn is_loopback(host: &TargetHost) -> bool {
    match host {
        TargetHost::Ipv4(ip) => ip.is_loopback(),
        TargetHost::Ipv6(ip) => ip.is_loopback(),
        TargetHost::Name(name) => is_localhost_domain(name),
    }
}

pub(crate) fn is_localhost_domain(name: &str) -> bool {
    let trimmed = name.trim().trim_end_matches('.');
    trimmed.eq_ignore_ascii_case("localhost")
        || trimmed
            .len()
            .checked_sub(b".localhost".len())
            .is_some_and(|idx| trimmed[idx..].eq_ignore_ascii_case(".localhost"))
}

pub(super) fn is_canonical_loopback(raw_url: &str, host: &TargetHost) -> bool {
    if !is_loopback(host) {
        return false;
    }
    let Some(raw_host) = extract_raw_host(raw_url) else {
        return false;
    };
    match host {
        TargetHost::Name(name) => raw_host.trim_end_matches('.').eq_ignore_ascii_case(name),
        TargetHost::Ipv4(ip) => raw_host == ip.to_string(),
        TargetHost::Ipv6(ip) => {
            !raw_host.contains('.')
                && raw_host
                    .strip_prefix('[')
                    .and_then(|rest| rest.strip_suffix(']'))
                    .and_then(|inner| inner.parse::<Ipv6Addr>().ok())
                    .is_some_and(|parsed| &parsed == ip)
        }
    }
}

fn extract_raw_host(raw_url: &str) -> Option<&str> {
    let trimmed = raw_url.trim();
    let (_, after_scheme) = trimmed.split_once("://")?;
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .filter(|part| !part.is_empty() && !part.contains('@'))?;
    if let Some(bracketed) = authority.strip_prefix('[') {
        let end = bracketed.find(']')?;
        return Some(&authority[..=end + 1]);
    }
    Some(authority.split(':').next().unwrap_or(authority))
}

pub(super) fn is_explicit_loopback_pattern(pattern: &str) -> bool {
    let cleaned = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    if cleaned.is_empty() || cleaned == "*" {
        return false;
    }
    if cleaned == "localhost" || cleaned == "*.localhost" || cleaned.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = cleaned.parse::<Ipv4Addr>() {
        return ip.is_loopback();
    }
    let bare_v6 = cleaned
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(&cleaned);
    !bare_v6.contains('.') && bare_v6.parse::<Ipv6Addr>().is_ok_and(|ip| ip.is_loopback())
}

pub(super) fn is_cloud_metadata_host(name: &str) -> bool {
    let host = name.trim().trim_end_matches('.').to_ascii_lowercase();
    host == "metadata.google.internal"
        || host.ends_with(".metadata.google.internal")
        || host == "metadata.goog"
        || host.ends_with(".metadata.goog")
        || host == "metadata.azure.internal"
        || host.ends_with(".metadata.azure.internal")
        || host == "metadata"
        || host == "instance-data"
        || host == "instance-data.ec2.internal"
        || host.ends_with(".ec2.internal")
}

pub(super) fn is_ssrf(host: &TargetHost) -> bool {
    match host {
        TargetHost::Name(name) => {
            is_loopback(host)
                || is_cloud_metadata_host(name)
                || obscure_ipv4(name).is_some_and(ipv4_blocked)
        }
        TargetHost::Ipv4(ip) => ipv4_blocked(*ip),
        TargetHost::Ipv6(ip) => ipv6_blocked(*ip),
    }
}

pub(crate) fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => ipv4_blocked(v4),
        IpAddr::V6(v6) => ipv6_blocked(v6),
    }
}

fn ipv4_blocked(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_this_net = octets[0] == 0;
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    let is_ietf_protocol = octets[0] == 192 && octets[1] == 0 && octets[2] == 0;
    let is_benchmark = octets[0] == 198 && (octets[1] & 0xfe) == 18;
    let is_reserved_or_broadcast = ip.is_broadcast() || octets[0] >= 240;
    is_this_net
        || ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || is_cgnat
        || is_ietf_protocol
        || is_benchmark
        || ip.is_multicast()
        || is_reserved_or_broadcast
}

fn ipv6_blocked(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    let is_deprecated_site_local = (seg[0] & 0xffc0) == 0xfec0;
    // 6to4 (`2002::/16`) embeds an IPv4 target in segments 1..=2.
    let is_6to4 = seg[0] == 0x2002;
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
        || is_deprecated_site_local
        || is_6to4
        || ip.is_multicast()
        || is_nat64(ip)
    {
        return true;
    }
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return ipv4_blocked(mapped);
    }
    if let Some(compat) = ip.to_ipv4() {
        return ipv4_blocked(compat);
    }
    false
}

fn is_nat64(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    // RFC 6052 well-known prefix `64:ff9b::/96` and RFC 8215 local-use `64:ff9b:1::/48`.
    seg[0] == 0x0064
        && seg[1] == 0xff9b
        && ((seg[2] == 0 && seg[3] == 0 && seg[4] == 0 && seg[5] == 0) || seg[2] == 0x0001)
}

pub(super) fn pattern_matches(pattern: &str, host: &TargetHost) -> bool {
    let pattern = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    if pattern.is_empty() {
        return false;
    }
    if pattern == "*" {
        return matches!(host, TargetHost::Name(_));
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

pub(super) fn display_host(host: &TargetHost) -> String {
    match host {
        TargetHost::Name(name) => name.clone(),
        TargetHost::Ipv4(ip) => ip.to_string(),
        TargetHost::Ipv6(ip) => ip.to_string(),
    }
}
