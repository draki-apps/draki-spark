//! Bounded, fast-fail loopback HTTP client for Chromium DevTools Protocol probes.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};

pub(crate) const CDP_TIMEOUT: Duration = Duration::from_millis(300);
pub(crate) const CDP_CONNECT_TIMEOUT: Duration = Duration::from_millis(100);
pub(crate) const MAX_CDP_HTTP_BYTES: usize = 1024 * 1024;
const MAX_CDP_HEADER_BYTES: usize = 16 * 1024;

enum HttpProgress {
    NeedMore,
    Complete(String),
    Invalid,
}

enum ChunkProgress {
    NeedMore,
    Done(Vec<u8>),
    Invalid,
}

fn is_safe_request_path(path: &str) -> bool {
    path.starts_with('/') && path.len() <= 256 && !path.bytes().any(|b| b <= 0x20 || b == 0x7f)
}

pub(crate) fn http_get_loopback(port: u16, path: &str, deadline: Instant) -> Option<String> {
    if !is_safe_request_path(path) {
        return None;
    }
    #[cfg(test)]
    if let Some(res) = super::test_transport::try_mem_loopback_fallback(port, path, deadline) {
        return res;
    }
    let rem = deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())?;
    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, rem.min(CDP_CONNECT_TIMEOUT)).ok()?;
    let _ = stream.set_nodelay(true);
    http_get_over_stream(
        &mut stream,
        port,
        path,
        deadline,
        |s, d| s.set_write_timeout(Some(d)),
        |s, d| s.set_read_timeout(Some(d)),
    )
}

pub(crate) fn http_get_over_stream<S: Read + Write>(
    stream: &mut S,
    port: u16,
    path: &str,
    deadline: Instant,
    mut set_write_timeout: impl FnMut(&mut S, Duration) -> std::io::Result<()>,
    mut set_read_timeout: impl FnMut(&mut S, Duration) -> std::io::Result<()>,
) -> Option<String> {
    if !is_safe_request_path(path) {
        return None;
    }
    let write_rem = deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())?;
    set_write_timeout(stream, write_rem).ok()?;
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;

    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    while raw.len() < MAX_CDP_HTTP_BYTES {
        let read_rem = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())?;
        set_read_timeout(stream, read_rem).ok()?;
        let room = (MAX_CDP_HTTP_BYTES - raw.len()).min(chunk.len());
        match stream.read(&mut chunk[..room]) {
            Ok(0) => return extract_http_200_body(&raw),
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                match inspect_http_progress(&raw) {
                    HttpProgress::Complete(body) => return Some(body),
                    HttpProgress::Invalid => return None,
                    HttpProgress::NeedMore => {}
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    None
}

pub(crate) fn extract_http_200_body(response: &[u8]) -> Option<String> {
    let (header_bytes, body_bytes) = split_http_headers(response)?;
    let (is_chunked, content_len) = parse_200_headers(header_bytes)?;
    match (is_chunked, content_len) {
        (true, _) => match decode_chunked(body_bytes, true) {
            ChunkProgress::Done(decoded) => Some(String::from_utf8_lossy(&decoded).into_owned()),
            ChunkProgress::NeedMore | ChunkProgress::Invalid => None,
        },
        (false, Some(len)) => body_bytes
            .get(..len)
            .map(|slice| String::from_utf8_lossy(slice).into_owned()),
        (false, None) => (body_bytes.len() <= MAX_CDP_HTTP_BYTES)
            .then(|| String::from_utf8_lossy(body_bytes).into_owned()),
    }
}

fn inspect_http_progress(raw: &[u8]) -> HttpProgress {
    const HTTP_PREFIX: &[u8] = b"HTTP/1.";
    let prefix_len = raw.len().min(HTTP_PREFIX.len());
    if !HTTP_PREFIX[..prefix_len].eq_ignore_ascii_case(&raw[..prefix_len]) {
        return HttpProgress::Invalid;
    }
    let Some((header_bytes, body_bytes)) = split_http_headers(raw) else {
        return if raw.len() > MAX_CDP_HEADER_BYTES {
            HttpProgress::Invalid
        } else {
            HttpProgress::NeedMore
        };
    };
    let Some((is_chunked, content_len)) = parse_200_headers(header_bytes) else {
        return HttpProgress::Invalid;
    };
    match (is_chunked, content_len) {
        (true, _) => match decode_chunked(body_bytes, false) {
            ChunkProgress::Done(decoded) => {
                HttpProgress::Complete(String::from_utf8_lossy(&decoded).into_owned())
            }
            ChunkProgress::NeedMore => HttpProgress::NeedMore,
            ChunkProgress::Invalid => HttpProgress::Invalid,
        },
        (false, Some(len)) => {
            if body_bytes.len() >= len {
                HttpProgress::Complete(String::from_utf8_lossy(&body_bytes[..len]).into_owned())
            } else {
                HttpProgress::NeedMore
            }
        }
        (false, None) => HttpProgress::NeedMore,
    }
}

fn parse_200_headers(header_bytes: &[u8]) -> Option<(bool, Option<usize>)> {
    if header_bytes.len() > MAX_CDP_HEADER_BYTES {
        return None;
    }
    let mut lines = std::str::from_utf8(header_bytes).ok()?.lines();
    let mut status_parts = lines.next()?.split_whitespace();
    let proto = status_parts.next()?;
    if !proto
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("HTTP/1."))
        || status_parts.next() != Some("200")
    {
        return None;
    }
    let (mut is_chunked, mut content_len) = (false, None);
    for (name, val) in lines.filter_map(|line| line.split_once(':')) {
        let key = name.trim();
        if key.eq_ignore_ascii_case("transfer-encoding") {
            if val
                .as_bytes()
                .windows(7)
                .any(|w| w.eq_ignore_ascii_case(b"chunked"))
            {
                is_chunked = true;
            }
        } else if key.eq_ignore_ascii_case("content-length") {
            let parsed = val.trim().parse::<usize>().ok()?;
            if parsed > MAX_CDP_HTTP_BYTES {
                return None;
            }
            content_len = Some(parsed);
        }
    }
    Some((is_chunked, content_len))
}

fn split_http_headers(raw: &[u8]) -> Option<(&[u8], &[u8])> {
    raw.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (&raw[..i], &raw[i + 4..]))
        .or_else(|| {
            raw.windows(2)
                .position(|w| w == b"\n\n")
                .map(|i| (&raw[..i], &raw[i + 2..]))
        })
}

fn decode_chunked(mut rest: &[u8], at_eof: bool) -> ChunkProgress {
    let mut out = Vec::new();
    loop {
        let Some(end) = rest.windows(2).position(|w| w == b"\r\n") else {
            return if at_eof || rest.len() > 128 {
                ChunkProgress::Invalid
            } else {
                ChunkProgress::NeedMore
            };
        };
        let Ok(line) = std::str::from_utf8(&rest[..end]) else {
            return ChunkProgress::Invalid;
        };
        let token = line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(token, 16) else {
            return ChunkProgress::Invalid;
        };
        if out
            .len()
            .checked_add(size)
            .is_none_or(|total| total > MAX_CDP_HTTP_BYTES)
        {
            return ChunkProgress::Invalid;
        }
        rest = &rest[end + 2..];
        if size == 0 {
            if at_eof || rest.starts_with(b"\r\n") || rest.windows(4).any(|w| w == b"\r\n\r\n") {
                return ChunkProgress::Done(out);
            }
            return if rest.len() > MAX_CDP_HEADER_BYTES {
                ChunkProgress::Invalid
            } else {
                ChunkProgress::NeedMore
            };
        }
        if rest.len() < size + 2 {
            return if at_eof {
                ChunkProgress::Invalid
            } else {
                ChunkProgress::NeedMore
            };
        }
        if &rest[size..size + 2] != b"\r\n" {
            return ChunkProgress::Invalid;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}
