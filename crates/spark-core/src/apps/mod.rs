//! Installed applications and preference panes, with Alfred-style keyword latching.

mod index;
mod localize;
mod macos;
mod rank;
mod xdg;

#[cfg(test)]
mod index_tests;
#[cfg(test)]
mod localize_tests;
#[cfg(test)]
mod scan_tests;

pub use index::{AppEntry, AppIndex};
pub use macos::{bundle_display_name, bundle_icon_candidates};
