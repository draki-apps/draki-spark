mod ai;
mod defaults;
mod general;
mod help;
mod hotkeys;
mod marks;
mod permissions;
mod plugins;
mod quicklinks;
mod snippets;
mod webdav;

#[allow(unused_imports)]
pub(crate) use ai::*;
pub(crate) use defaults::default_state;
#[allow(unused_imports)]
pub(crate) use general::*;
#[allow(unused_imports)]
pub(crate) use help::*;
#[allow(unused_imports)]
pub(crate) use hotkeys::*;
#[allow(unused_imports)]
pub(crate) use marks::*;
#[allow(unused_imports)]
pub(crate) use permissions::*;
#[allow(unused_imports)]
pub(crate) use plugins::*;
#[allow(unused_imports)]
pub(crate) use quicklinks::*;
#[allow(unused_imports)]
pub(crate) use snippets::*;
#[allow(unused_imports)]
pub(crate) use webdav::*;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_ai;
#[cfg(test)]
mod tests_autostart;
#[cfg(test)]
mod tests_help;
#[cfg(test)]
mod tests_history;
