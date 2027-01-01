//! Linux color pickers.
//!
//! Tries GNOME Wayland/X11 `org.freedesktop.portal.Screenshot.PickColor` over GDBus
//! first (bounded by 60s timeout), then falls back to `hyprpicker`, `xcolor`, and `zenity`.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::process::{ExitStatus, Stdio};
use std::time::{Duration, Instant};

use tokio::io::AsyncReadExt;

use super::parse::{PortalColorOutcome, parse_gdbus_pick_color, parse_picker_output};

pub(super) const PICKER_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_PICKER_OUTPUT_BYTES: usize = 64 * 1024;
const PORTAL_UNAVAILABLE_EXIT: i32 = 127;

/// GDBus session script for GJS (`gnome-shell`'s built-in SpiderMonkey GDBus runtime).
/// Keeps one D-Bus connection alive across `Request::Response` subscription and `PickColor`.
const GJS_PORTAL_PICK_COLOR: &str = r"
const { Gio, GLib } = imports.gi;
try {
  const bus = Gio.bus_get_sync(Gio.BusType.SESSION, null);
  const sender = bus.get_unique_name().slice(1).replace(/\./g, '_');
  const token = 'spark_pick_' + GLib.get_monotonic_time();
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
  const reply = bus.call_sync(
    'org.freedesktop.portal.Desktop',
    '/org/freedesktop/portal/desktop',
    'org.freedesktop.portal.Screenshot',
    'PickColor',
    new GLib.Variant('(sa{sv})', ['', { handle_token: new GLib.Variant('s', token) }]),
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

/// PyGObject GDBus fallback when `gjs` is absent (e.g. non-GNOME portal desktops).
const PY_PORTAL_PICK_COLOR: &str = r"
import os, sys
try:
    from gi.repository import Gio, GLib
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    sender = bus.get_unique_name()[1:].replace('.', '_')
    token = f'spark_pick_{os.getpid()}'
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
    reply = bus.call_sync(
        'org.freedesktop.portal.Desktop',
        '/org/freedesktop/portal/desktop',
        'org.freedesktop.portal.Screenshot',
        'PickColor',
        GLib.Variant('(sa{sv})', ('', {'handle_token': GLib.Variant('s', token)})),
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

#[derive(Debug)]
enum PickerAttempt {
    Missing,
    Cancelled,
    Picked(String),
    Failed(std::io::Error),
}

#[derive(Debug)]
enum RawRun {
    Missing,
    Completed(ExitStatus, Vec<u8>),
    Failed(std::io::Error),
}

pub(super) async fn sample_screen_color() -> anyhow::Result<Option<String>> {
    let deadline = Instant::now() + PICKER_TIMEOUT;

    let gdbus_candidates: &[(&str, &[&str])] = &[
        ("gjs", &["-c", GJS_PORTAL_PICK_COLOR]),
        ("python3", &["-c", PY_PORTAL_PICK_COLOR]),
        (
            "gdbus",
            &[
                "call",
                "--session",
                "--dest",
                "org.gnome.Shell.Screenshot",
                "--object-path",
                "/org/gnome/Shell/Screenshot",
                "--method",
                "org.gnome.Shell.Screenshot.PickColor",
            ],
        ),
    ];

    for (program, args) in gdbus_candidates {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            anyhow::bail!(
                "screen color picker timed out after {}s",
                PICKER_TIMEOUT.as_secs()
            );
        };
        match run_gdbus_picker(program, args, remaining).await {
            PickerAttempt::Missing => continue,
            PickerAttempt::Cancelled => return Ok(None),
            PickerAttempt::Picked(hex) => return Ok(Some(hex)),
            PickerAttempt::Failed(error) => {
                anyhow::bail!("`{program}` PickColor failed: {error}");
            }
        }
    }

    const FALLBACK_CANDIDATES: &[(&str, &[&str])] = &[
        ("hyprpicker", &["-n", "-f", "hex"]),
        ("xcolor", &[]),
        ("zenity", &["--color-selection"]),
    ];
    for (program, args) in FALLBACK_CANDIDATES {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            anyhow::bail!(
                "screen color picker timed out after {}s",
                PICKER_TIMEOUT.as_secs()
            );
        };
        match run_external_picker(program, args, remaining).await {
            PickerAttempt::Missing => continue,
            PickerAttempt::Cancelled => return Ok(None),
            PickerAttempt::Picked(hex) => return Ok(Some(hex)),
            PickerAttempt::Failed(error) => {
                anyhow::bail!("failed to launch `{program}`: {error}");
            }
        }
    }
    anyhow::bail!(
        "No screen color picker found. Enable `xdg-desktop-portal` (`org.freedesktop.portal.Screenshot`) or install `hyprpicker`, `xcolor`, or `zenity`, then try Pick Color from Screen again."
    )
}

async fn run_gdbus_picker(program: &str, args: &[&str], timeout: Duration) -> PickerAttempt {
    match spawn_bounded(program, args, timeout).await {
        RawRun::Missing => PickerAttempt::Missing,
        RawRun::Failed(err) => PickerAttempt::Failed(err),
        RawRun::Completed(status, buf) => {
            if status.code() == Some(PORTAL_UNAVAILABLE_EXIT) || !status.success() {
                return PickerAttempt::Missing;
            }
            match parse_gdbus_pick_color(&String::from_utf8_lossy(&buf)) {
                PortalColorOutcome::Picked(hex) => PickerAttempt::Picked(hex),
                PortalColorOutcome::Cancelled => PickerAttempt::Cancelled,
                PortalColorOutcome::Unavailable | PortalColorOutcome::Malformed => {
                    PickerAttempt::Missing
                }
            }
        }
    }
}

async fn run_external_picker(program: &str, args: &[&str], timeout: Duration) -> PickerAttempt {
    match spawn_bounded(program, args, timeout).await {
        RawRun::Missing => PickerAttempt::Missing,
        RawRun::Failed(err) => PickerAttempt::Failed(err),
        RawRun::Completed(_status, buf) => {
            match parse_picker_output(&String::from_utf8_lossy(&buf)) {
                Some(hex) => PickerAttempt::Picked(hex),
                None => PickerAttempt::Cancelled,
            }
        }
    }
}

async fn spawn_bounded(program: &str, args: &[&str], timeout: Duration) -> RawRun {
    let mut child = match tokio::process::Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return RawRun::Missing;
        }
        Err(error) => return RawRun::Failed(error),
    };
    let mut stdout_pipe = child.stdout.take();
    let mut buf = Vec::new();
    let wait_and_read = async {
        if let Some(pipe) = stdout_pipe.as_mut() {
            pipe.take(MAX_PICKER_OUTPUT_BYTES as u64)
                .read_to_end(&mut buf)
                .await?;
        }
        child.wait().await
    };
    match tokio::time::timeout(timeout, wait_and_read).await {
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            RawRun::Failed(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("`{program}` timed out after {}s", timeout.as_secs()),
            ))
        }
        Ok(Err(error)) => {
            let _ = child.kill().await;
            RawRun::Failed(error)
        }
        Ok(Ok(status)) => RawRun::Completed(status, buf),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn external_picker_kills_hung_subprocess_on_timeout() {
        assert_eq!(PICKER_TIMEOUT, Duration::from_secs(60));
        #[cfg(unix)]
        {
            let attempt =
                run_external_picker("/bin/sleep", &["5"], Duration::from_millis(60)).await;
            assert!(
                matches!(attempt, PickerAttempt::Failed(ref err) if err.kind() == std::io::ErrorKind::TimedOut),
                "expected timeout, got {attempt:?}"
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn gdbus_portal_picker_parses_rgb_cancel_and_falls_back_on_unavailable() {
        let picked = run_gdbus_picker(
            "/bin/echo",
            &["(uint32 0, {'color': <(0.2196078431372549, 0.7411764705882353, 0.9725490196078431)>})"],
            Duration::from_secs(2),
        )
        .await;
        assert!(
            matches!(picked, PickerAttempt::Picked(ref hex) if hex == "#38BDF8"),
            "got {picked:?}"
        );

        let cancelled = run_gdbus_picker(
            "/bin/echo",
            &["(uint32 1, @a{sv} {})"],
            Duration::from_secs(2),
        )
        .await;
        assert!(
            matches!(cancelled, PickerAttempt::Cancelled),
            "got {cancelled:?}"
        );

        let unavailable =
            run_gdbus_picker("/bin/sh", &["-c", "exit 127"], Duration::from_secs(2)).await;
        assert!(
            matches!(unavailable, PickerAttempt::Missing),
            "got {unavailable:?}"
        );
    }
}
