//! Installed applications and preference panes, with Alfred-style keyword latching.

mod bplist;
mod index;
mod localize;
mod macos;
mod rank;
mod windows;
mod windows_parse;
mod xdg;
mod xdg_icons;

#[cfg(test)]
mod hardening_tests;
#[cfg(test)]
mod index_tests;
#[cfg(test)]
mod localize_tests;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod scan_tests;

pub use index::{AppEntry, AppIndex};
pub use macos::{bundle_display_name, bundle_icon_candidates};
pub use xdg_icons::{
    desktop_icon_path, desktop_icon_value, freedesktop_icon_roots, resolve_freedesktop_icon,
    resolve_freedesktop_icon_in,
};
