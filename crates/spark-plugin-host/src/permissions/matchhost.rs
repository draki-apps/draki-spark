use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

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
    let hex = host
        .strip_prefix("0x")
        .or_else(|| host.strip_prefix("0X"))?;
    if hex.is_empty() || hex.len() > 8 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(Ipv4Addr::from)
}

pub(super) fn is_loopback(host: &TargetHost) -> bool {
    match host {
        TargetHost::Ipv4(ip) => ip.is_loopback(),
        TargetHost::Ipv6(ip) => ip.is_loopback(),
        TargetHost::Name(name) => name == "localhost" || name.ends_with(".localhost"),
    }
}

pub(super) fn is_ssrf(host: &TargetHost) -> bool {
    match host {
        TargetHost::Name(name) => is_loopback(host) || obscure_ipv4(name).is_some_and(ipv4_blocked),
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
    let is_reserved_or_broadcast = ip.is_broadcast() || octets[0] >= 240;
    is_this_net
        || ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || is_cgnat
        || ip.is_multicast()
        || is_reserved_or_broadcast
}

fn ipv6_blocked(ip: Ipv6Addr) -> bool {
    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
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
