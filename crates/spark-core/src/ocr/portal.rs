//! GNOME / Freedesktop `org.freedesktop.portal.Screenshot.Screenshot` interactive capture
//! and `file://` URI parsing + temporary file cleanup.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::guard::{MAX_OCR_IMAGE_BYTES, is_special_file_type};

pub(crate) const PORTAL_CAPTURE_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const PORTAL_UNAVAILABLE_EXIT: i32 = 127;

/// GDBus session script for GJS (`gnome-shell`'s built-in SpiderMonkey GDBus runtime).
/// Calls `org.freedesktop.portal.Screenshot.Screenshot` with `interactive=true, modal=true`.
pub(crate) const GJS_PORTAL_SCREENSHOT: &str = r"
const { Gio, GLib } = imports.gi;
try {
  const bus = Gio.bus_get_sync(Gio.BusType.SESSION, null);
  const sender = bus.get_unique_name().slice(1).replace(/\./g, '_');
  const token = 'spark_ocr_' + GLib.get_monotonic_time();
  let expected = '/org/freedesktop/portal/desktop/request/' + sender + '/' + token;
  let actual = null;
  let done = false;
  const loop = new GLib.MainLoop(null, false);
  const sub = bus.signal_subscribe(
    'org.freedesktop.portal.Desktop',
    'org.freedesktop.portal.Request',
    'Response',
    null,
    null,
    Gio.DBusSignalFlags.NONE,
    (_c, _s, path, _i, _sig, params) => {
      if (path === expected || (actual && path === actual)) {
        print(params.print(true));
        done = true;
        if (loop.is_running()) loop.quit();
      }
    }
  );
  const opts = {
    handle_token: new GLib.Variant('s', token),
    interactive: new GLib.Variant('b', true),
    modal: new GLib.Variant('b', true),
  };
  const reply = bus.call_sync(
    'org.freedesktop.portal.Desktop',
    '/org/freedesktop/portal/desktop',
    'org.freedesktop.portal.Screenshot',
    'Screenshot',
    new GLib.Variant('(sa{sv})', ['', opts]),
    new GLib.VariantType('(o)'),
    Gio.DBusCallFlags.NONE,
    -1,
    null
  );
  actual = reply.deepUnpack()[0];
  if (!done) loop.run();
  bus.signal_unsubscribe(sub);
  imports.system.exit(done ? 0 : 127);
} catch (_e) {
  imports.system.exit(127);
}
";

/// PyGObject GDBus fallback when `gjs` is absent.
pub(crate) const PY_PORTAL_SCREENSHOT: &str = r"
import os, sys
try:
    from gi.repository import Gio, GLib
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    sender = bus.get_unique_name()[1:].replace('.', '_')
    token = f'spark_ocr_{os.getpid()}'
    expected = f'/org/freedesktop/portal/desktop/request/{sender}/{token}'
    actual = [None]
    done = [False]
    loop = GLib.MainLoop()
    def on_resp(_c, _s, path, _i, _sig, params):
        if path == expected or (actual[0] and path == actual[0]):
            sys.stdout.write(params.print_(True) + '\n')
            sys.stdout.flush()
            done[0] = True
            if loop.is_running():
                loop.quit()
    sub = bus.signal_subscribe(
        'org.freedesktop.portal.Desktop',
        'org.freedesktop.portal.Request',
        'Response',
        None,
        None,
        Gio.DBusSignalFlags.NONE,
        on_resp,
    )
    opts = {
        'handle_token': GLib.Variant('s', token),
        'interactive': GLib.Variant('b', True),
        'modal': GLib.Variant('b', True),
    }
    reply = bus.call_sync(
        'org.freedesktop.portal.Desktop',
        '/org/freedesktop/portal/desktop',
        'org.freedesktop.portal.Screenshot',
        'Screenshot',
        GLib.Variant('(sa{sv})', ('', opts)),
        GLib.VariantType('(o)'),
        Gio.DBusCallFlags.NONE,
        -1,
        None,
    )
    actual[0] = reply.unpack()[0]
    if not done[0]:
        loop.run()
    bus.signal_unsubscribe(sub)
    sys.exit(0 if done[0] else 127)
except Exception:
    sys.exit(127)
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PortalScreenshotOutcome {
    SavedUri(String),
    Cancelled,
    Unavailable,
    Malformed,
}

pub(crate) fn is_gnome_session() -> bool {
    if std::env::var_os("GNOME_DESKTOP_SESSION_ID").is_some() {
        return true;
    }
    for key in ["XDG_CURRENT_DESKTOP", "DESKTOP_SESSION"] {
        if let Some(val) = std::env::var_os(key)
            && val.to_string_lossy().to_ascii_lowercase().contains("gnome")
        {
            return true;
        }
    }
    false
}

/// Parses GDBus `org.freedesktop.portal.Screenshot.Screenshot` `Request::Response` output.
pub(crate) fn parse_portal_screenshot_response(text: &str) -> PortalScreenshotOutcome {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return PortalScreenshotOutcome::Malformed;
    }

    if let Some(inner) = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')'))
        && let Some((head, rest)) = inner.split_once(',')
        && rest.contains('{')
    {
        let head = head.trim();
        let code_text = head.strip_prefix("uint32").map(str::trim).unwrap_or(head);
        if let Ok(code) = code_text.parse::<u32>() {
            return match code {
                0 => extract_uri_value(rest)
                    .map(PortalScreenshotOutcome::SavedUri)
                    .unwrap_or(PortalScreenshotOutcome::Malformed),
                1 => PortalScreenshotOutcome::Cancelled,
                2 => PortalScreenshotOutcome::Unavailable,
                _ => PortalScreenshotOutcome::Malformed,
            };
        }
    }

    if trimmed.contains("'uri'") || trimmed.contains("\"uri\"") {
        return extract_uri_value(trimmed)
            .map(PortalScreenshotOutcome::SavedUri)
            .unwrap_or(PortalScreenshotOutcome::Malformed);
    }

    PortalScreenshotOutcome::Malformed
}

fn extract_uri_value(text: &str) -> Option<String> {
    let after_key = if let Some(idx) = text.find("'uri'") {
        &text[idx + "'uri'".len()..]
    } else {
        let idx = text.find("\"uri\"")?;
        &text[idx + "\"uri\"".len()..]
    };
    let after_colon = after_key.trim_start().strip_prefix(':')?.trim_start();
    let after_variant = after_colon
        .strip_prefix('<')
        .unwrap_or(after_colon)
        .trim_start();
    let after_type = after_variant
        .strip_prefix("string")
        .map(str::trim_start)
        .unwrap_or(after_variant);
    let quote = after_type.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let mut out = String::new();
    let mut chars = after_type[quote.len_utf8()..].chars();
    let mut closed = false;
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            let escaped = chars.next()?;
            out.push(escaped);
        } else if ch == quote {
            closed = true;
            break;
        } else {
            out.push(ch);
        }
    }
    if !closed || out.is_empty() {
        return None;
    }
    Some(out)
}

/// Converts a local `file://` URI returned by `xdg-desktop-portal` into a filesystem [`PathBuf`].
pub(crate) fn parse_file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let trimmed = uri.trim();
    if trimmed.len() <= 7 || !trimmed[..7].eq_ignore_ascii_case("file://") {
        return None;
    }
    if trimmed
        .chars()
        .any(|ch| ch == '\0' || ch == '?' || ch == '#' || ch.is_control())
    {
        return None;
    }
    let rest = &trimmed[7..];
    let raw_path = if rest.starts_with('/') {
        rest
    } else if rest.len() > "localhost/".len()
        && rest[.."localhost/".len()].eq_ignore_ascii_case("localhost/")
    {
        &rest["localhost".len()..]
    } else {
        return None;
    };

    let decoded = percent_decode_no_nul(raw_path)?;
    if decoded.is_empty() || decoded == b"/" {
        return None;
    }

    let normalized = if decoded.len() >= 4
        && decoded[0] == b'/'
        && decoded[1].is_ascii_alphabetic()
        && decoded[2] == b':'
        && decoded[3] == b'/'
    {
        &decoded[1..]
    } else {
        decoded.as_slice()
    };

    bytes_to_path_buf(normalized)
}

fn percent_decode_no_nul(input: &str) -> Option<Vec<u8>> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] == b'%' {
            let hi = hex_nibble(*bytes.get(idx + 1)?)?;
            let lo = hex_nibble(*bytes.get(idx + 2)?)?;
            let decoded = (hi << 4) | lo;
            if decoded == 0 {
                return None;
            }
            out.push(decoded);
            idx += 3;
        } else {
            if bytes[idx] == 0 {
                return None;
            }
            out.push(bytes[idx]);
            idx += 1;
        }
    }
    Some(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn bytes_to_path_buf(bytes: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        Some(PathBuf::from(OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(bytes).ok().map(PathBuf::from)
    }
}

/// Copies the portal's temporary screenshot into `out_path` after verifying it is a regular,
/// size-bounded file (`<= 32 MiB`), and removes regular `portal_path` files unconditionally.
pub(crate) fn relocate_and_cleanup_portal_file(
    portal_path: &Path,
    out_path: &Path,
) -> io::Result<()> {
    if portal_path == out_path {
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(portal_path)?;
    let ft = meta.file_type();
    if ft.is_symlink() || is_special_file_type(&ft) || !meta.is_file() {
        if ft.is_symlink() {
            let _ = std::fs::remove_file(portal_path);
        }
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "portal screenshot URI does not point to a regular file",
        ));
    }
    if meta.len() == 0 || meta.len() > MAX_OCR_IMAGE_BYTES {
        let _ = std::fs::remove_file(portal_path);
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "portal screenshot exceeds 32 MiB OCR safety cap or is empty",
        ));
    }
    let copy_res = copy_bounded_regular_file(portal_path, out_path, MAX_OCR_IMAGE_BYTES);
    let _ = std::fs::remove_file(portal_path);
    copy_res
}

fn copy_bounded_regular_file(src: &Path, dst: &Path, cap: u64) -> io::Result<()> {
    let src_file = File::open(src)?;
    let opened = src_file.metadata()?;
    if is_special_file_type(&opened.file_type()) || !opened.is_file() || opened.len() > cap {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "opened portal screenshot failed regular-file bounds check",
        ));
    }
    if std::fs::symlink_metadata(dst).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = std::fs::remove_file(dst);
    }
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    src_file.take(cap + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > cap {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "portal screenshot grew past safety limit",
        ));
    }
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut dst_file = opts.open(dst)?;
    dst_file.write_all(&bytes)
}

pub(crate) fn cleanup_portal_stdout_file(stdout: &[u8]) {
    if stdout.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(stdout);
    if let PortalScreenshotOutcome::SavedUri(uri) = parse_portal_screenshot_response(&text)
        && let Some(path) = parse_file_uri_to_path(&uri)
        && std::fs::symlink_metadata(&path)
            .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
    {
        let _ = std::fs::remove_file(path);
    }
}
