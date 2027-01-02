//! Screen eyedropper.
//!
//! macOS uses `NSColorSampler` (no Screen Recording permission). Linux tries GNOME
//! `org.freedesktop.portal.Screenshot.PickColor` over GDBus first, then falls back
//! to `hyprpicker`, `xcolor`, and `zenity`. Windows samples the desktop pixel at
//! the cursor click (`GetCursorPos` + `GetDC(NULL)` / `GetPixel`, `Esc` to cancel).

mod parse;

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "windows", test))]
mod windows;

use std::future::Future;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

pub(crate) const EYEDROPPER_TIMEOUT: Duration = Duration::from_secs(60);

/// Samples one screen color. A cancelled token returns `Ok(None)` without waiting.
pub async fn pick_screen_color(cancel: &CancellationToken) -> anyhow::Result<Option<String>> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    if let Some(fixture) = spark_core::bdd_fixture::active()
        && let Some(color) = fixture.picked_color()
    {
        return Ok(Some(color));
    }
    pick_with_timeout(cancel, EYEDROPPER_TIMEOUT, sample_screen_color()).await
}

async fn pick_with_timeout<Fut>(
    cancel: &CancellationToken,
    timeout: Duration,
    sampler: Fut,
) -> anyhow::Result<Option<String>>
where
    Fut: Future<Output = anyhow::Result<Option<String>>>,
{
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Ok(None),
        _ = tokio::time::sleep(timeout) => anyhow::bail!(
            "screen color picker timed out after {}s",
            timeout.as_secs()
        ),
        picked = sampler => picked,
    }
}

#[cfg(target_os = "macos")]
async fn sample_screen_color() -> anyhow::Result<Option<String>> {
    macos::pick_color().await
}

#[cfg(target_os = "linux")]
async fn sample_screen_color() -> anyhow::Result<Option<String>> {
    linux::sample_screen_color().await
}

#[cfg(target_os = "windows")]
async fn sample_screen_color() -> anyhow::Result<Option<String>> {
    windows::sample_screen_color().await
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn sample_screen_color() -> impl std::future::Future<Output = anyhow::Result<Option<String>>> + Send
{
    std::future::ready(Err(anyhow::anyhow!(
        "Screen color picking is not supported on this operating system. Paste a #RRGGBB value after `color `."
    )))
}

#[cfg_attr(
    not(any(target_os = "macos", target_os = "linux", test)),
    allow(dead_code)
)]
pub(crate) fn srgb_components_to_hex(red: f64, green: f64, blue: f64) -> String {
    fn channel(value: f64) -> u8 {
        if value.is_nan() {
            return 0;
        }
        let clamped = value.clamp(0.0, 1.0);
        (clamped * 255.0).round() as u8
    }
    format!(
        "#{:02X}{:02X}{:02X}",
        channel(red),
        channel(green),
        channel(blue)
    )
}

#[cfg(test)]
mod tests {
    use super::parse::{PortalColorOutcome, parse_gdbus_pick_color};
    use super::*;

    #[test]
    fn srgb_components_to_hex_clamps_and_rounds() {
        assert_eq!(srgb_components_to_hex(0.0, 0.0, 0.0), "#000000");
        assert_eq!(srgb_components_to_hex(1.0, 1.0, 1.0), "#FFFFFF");
        assert_eq!(srgb_components_to_hex(-0.4, 1.4, 0.5), "#00FF80");
        assert_eq!(
            srgb_components_to_hex(f64::NAN, f64::INFINITY, f64::NEG_INFINITY),
            "#00FF00"
        );
        assert_eq!(
            srgb_components_to_hex(56.0 / 255.0, 189.0 / 255.0, 248.0 / 255.0),
            "#38BDF8"
        );
    }

    #[test]
    fn gdbus_pick_color_parses_edges_clamps_out_of_range_and_handles_cancel_or_malformed() {
        assert_eq!(
            parse_gdbus_pick_color("(uint32 0, {'color': <(0.0, 0.0, 0.0)>})"),
            PortalColorOutcome::Picked("#000000".to_owned())
        );
        assert_eq!(
            parse_gdbus_pick_color("(uint32 0, {'color': <(1.0, 1.0, 1.0)>})"),
            PortalColorOutcome::Picked("#FFFFFF".to_owned())
        );
        assert_eq!(
            parse_gdbus_pick_color(
                "(uint32 0, {'color': <(0.2196078431372549, 0.7411764705882353, 0.9725490196078431)>})"
            ),
            PortalColorOutcome::Picked("#38BDF8".to_owned())
        );
        assert_eq!(
            parse_gdbus_pick_color("(uint32 0, {'color': <(double 0.2, double 0.4, double 0.6)>})"),
            PortalColorOutcome::Picked("#336699".to_owned())
        );
        assert_eq!(
            parse_gdbus_pick_color("({'color': <(0.5, 0.25, 0.75)>},)"),
            PortalColorOutcome::Picked("#8040BF".to_owned())
        );
        assert_eq!(
            parse_gdbus_pick_color("(0.0, 0.5, 1.0)"),
            PortalColorOutcome::Picked("#0080FF".to_owned())
        );
        assert_eq!(
            parse_gdbus_pick_color("(uint32 0, {'color': <(-0.35, 1.65, 0.5)>})"),
            PortalColorOutcome::Picked("#00FF80".to_owned())
        );

        assert_eq!(
            parse_gdbus_pick_color("(uint32 1, @a{sv} {})"),
            PortalColorOutcome::Cancelled
        );
        assert_eq!(
            parse_gdbus_pick_color("(1, {})"),
            PortalColorOutcome::Cancelled
        );
        assert_eq!(
            parse_gdbus_pick_color("(uint32 2, @a{sv} {})"),
            PortalColorOutcome::Unavailable
        );

        for malformed in [
            "",
            "   ",
            "Error: GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown",
            "(objectpath '/org/freedesktop/portal/desktop/request/1_99/spark_1',)",
            "(uint32 0, @a{sv} {})",
            "(uint32 9, {'color': <(0.1, 0.2, 0.3)>})",
            "(uint32 0, {'color': <(0.1, 0.2)>})",
            "(uint32 0, {'color': <(0.1, 0.2, 0.3, 0.4)>})",
            "(uint32 0, {'color': <(nan, 0.5, 0.5)>})",
            "(uint32 0, {'color': <(inf, 0.5, 0.5)>})",
        ] {
            assert_eq!(
                parse_gdbus_pick_color(malformed),
                PortalColorOutcome::Malformed,
                "expected Malformed for {malformed:?}"
            );
        }
    }

    #[test]
    fn picker_output_parses_hex_and_rgb() {
        assert_eq!(
            super::parse::parse_picker_output("#38bdf8").as_deref(),
            Some("#38BDF8")
        );
        assert_eq!(
            super::parse::parse_picker_output("rgb(56, 189, 248)").as_deref(),
            Some("#38BDF8")
        );
        assert_eq!(
            super::parse::parse_picker_output("rgba(56, 189, 248, 1)").as_deref(),
            Some("#38BDF8")
        );
        assert!(super::parse::parse_picker_output("").is_none());
        assert!(super::parse::parse_picker_output("nope").is_none());
        assert!(super::parse::parse_picker_output("rgb(56, 189, 999)").is_none());
    }

    #[tokio::test]
    async fn cancelled_pick_does_not_wait_and_timeout_aborts_hung_sampler() {
        let pre_cancelled = CancellationToken::new();
        pre_cancelled.cancel();
        assert!(pick_screen_color(&pre_cancelled).await.unwrap().is_none());

        let sampled = pick_with_timeout(&CancellationToken::new(), Duration::from_secs(5), async {
            Ok(Some("#38BDF8".to_owned()))
        })
        .await
        .unwrap();
        assert_eq!(sampled.as_deref(), Some("#38BDF8"));

        let inflight_cancel = CancellationToken::new();
        let trigger = inflight_cancel.clone();
        let cancelled_mid_flight =
            pick_with_timeout(&inflight_cancel, Duration::from_secs(5), async move {
                trigger.cancel();
                std::future::pending::<anyhow::Result<Option<String>>>().await
            })
            .await
            .unwrap();
        assert!(cancelled_mid_flight.is_none());

        let err = pick_with_timeout(
            &CancellationToken::new(),
            Duration::from_millis(40),
            std::future::pending(),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("timed out"), "{err}");
    }

    #[tokio::test]
    async fn bdd_fixture_returns_deterministic_picked_color_and_respects_cancel() {
        use spark_core::bdd_fixture::{BddFixture, with_test_fixture_async};

        let fixture = BddFixture {
            picked_color: Some("  #38BDF8 \n".to_owned()),
            ..BddFixture::default()
        };
        with_test_fixture_async(fixture, async {
            let color = pick_screen_color(&CancellationToken::new()).await.unwrap();
            assert_eq!(color.as_deref(), Some("#38BDF8"));

            let cancelled = CancellationToken::new();
            cancelled.cancel();
            assert!(pick_screen_color(&cancelled).await.unwrap().is_none());
        })
        .await;
    }
}
