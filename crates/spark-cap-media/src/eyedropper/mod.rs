//! Screen eyedropper.
//!
//! macOS uses `NSColorSampler` (no Screen Recording permission). Linux tries
//! `hyprpicker`, `xcolor`, then `zenity`. Windows returns a clear error.

mod parse;

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

use tokio_util::sync::CancellationToken;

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
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Ok(None),
        picked = sample_screen_color() => picked,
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
fn sample_screen_color() -> impl std::future::Future<Output = anyhow::Result<Option<String>>> + Send
{
    std::future::ready(Err(anyhow::anyhow!(
        "Screen color picking is not available on Windows yet. Copy a #RRGGBB value and search `color #RRGGBB`."
    )))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn sample_screen_color() -> impl std::future::Future<Output = anyhow::Result<Option<String>>> + Send
{
    std::future::ready(Err(anyhow::anyhow!(
        "Screen color picking is not supported on this operating system. Paste a #RRGGBB value after `color `."
    )))
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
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
    async fn cancelled_pick_does_not_wait() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(pick_screen_color(&cancel).await.unwrap().is_none());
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
