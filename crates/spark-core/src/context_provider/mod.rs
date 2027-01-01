//! Pluggable frontmost-app file and directory context.
//!
//! Finder, terminals, editors, and third-party file managers all expose the same
//! [`ActiveContext`] so launcher navigation, search, hashing, archives, and plugins
//! do not each grow their own front-app probe. Platform calls are bounded and never
//! raise an Accessibility prompt; parsers stay pure so they run in unit tests.

#[cfg(target_os = "macos")]
mod ax;
mod finder;
mod paths;
mod platform;
mod provider;
mod rules;
mod terminal;

#[cfg(test)]
mod support;

pub use provider::{
    ActiveContext, ContextProvider, ContextProviderRegistry, EditorProvider, FinderProvider,
    FrontmostAppRef, TerminalProvider, ThirdPartyFileManagerProvider,
};
