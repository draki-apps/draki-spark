//! Platform backends for tab listing, focus, and page HTML.

#[cfg(not(target_os = "macos"))]
use spark_plugin_sdk::browser_config::EnabledBrowsers;

use crate::catalog::{ActiveBrowserTab, BrowserSpec, BrowserTab};
use crate::html::ActiveTabPage;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_running;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(not(target_os = "macos"))]
pub(crate) fn list_open_tabs(enabled: EnabledBrowsers) -> Vec<BrowserTab> {
    #[cfg(target_os = "linux")]
    {
        linux::list_open_tabs(enabled)
    }
    #[cfg(target_os = "windows")]
    {
        windows::list_open_tabs(enabled)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = enabled;
        Vec::new()
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn list_tabs(spec: BrowserSpec) -> Vec<BrowserTab> {
    #[cfg(target_os = "macos")]
    {
        macos::list_tabs(spec)
    }
    #[cfg(target_os = "linux")]
    {
        linux::list_tabs(spec)
    }
    #[cfg(target_os = "windows")]
    {
        windows::list_tabs(spec)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = spec;
        Vec::new()
    }
}

pub(crate) fn active_tab(spec: BrowserSpec) -> Option<ActiveBrowserTab> {
    #[cfg(target_os = "macos")]
    {
        macos::active_tab(spec)
    }
    #[cfg(target_os = "linux")]
    {
        linux::active_tab(spec)
    }
    #[cfg(target_os = "windows")]
    {
        windows::active_tab(spec)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = spec;
        None
    }
}

pub(crate) fn focus(spec: BrowserSpec, window_index: u32, tab_index: u32) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        macos::focus(spec, window_index, tab_index)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (spec, window_index, tab_index);
        anyhow::bail!("browser tab switching is unavailable on this platform")
    }
}

pub(crate) fn page_html(spec: BrowserSpec) -> Option<ActiveTabPage> {
    #[cfg(target_os = "macos")]
    {
        macos::page_html(spec)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = spec;
        None
    }
}
