//! Process manager (`top`): live CPU and memory snapshot with safe signals.

mod executil;
mod items;
mod model;
mod names;
mod parse;
pub(crate) mod plugin;
mod query;
mod rank;
mod signal;
mod stats;

#[cfg(test)]
mod support;
#[cfg(test)]
mod tests;

pub use plugin::{execute_with, query_with};
