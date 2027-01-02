//! Pluggable frontmost-app file and directory context.
//!
//! Finder, File Explorer, GNOME Files (Nautilus), terminals, editors, and third-party
//! file managers all expose the same [`ActiveContext`] so launcher navigation, search,
//! hashing, archives, and plugins do not each grow their own front-app probe. Platform
//! calls are bounded and never raise an Accessibility prompt; parsers stay pure so they
//! run in unit tests across macOS, Linux, and Windows.

#[cfg(target_os = "macos")]
mod ax;
#[cfg(any(target_os = "windows", test))]
mod explorer;
mod finder;
#[cfg(any(target_os = "linux", test))]
mod nautilus;
mod paths;
mod platform;
mod provider;
mod rules;
mod subproc;
mod terminal;
#[cfg(target_os = "windows")]
pub(crate) mod win32_ffi;

#[cfg(test)]
mod support;

#[cfg(target_os = "macos")]
pub(crate) use platform::read_focused_ax_role;
#[cfg(target_os = "linux")]
pub(crate) use platform::run_command_utf8;
pub(crate) use provider::focus_target;
pub use provider::{
    ActiveContext, ContextProvider, ContextProviderRegistry, EditorProvider, FinderProvider,
    FrontmostAppRef, TerminalProvider, ThirdPartyFileManagerProvider,
};
