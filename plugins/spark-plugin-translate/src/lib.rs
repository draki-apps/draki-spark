#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod hits;
mod parse;
mod query;

#[cfg(target_arch = "wasm32")]
mod guest;

#[cfg(test)]
mod tests;
