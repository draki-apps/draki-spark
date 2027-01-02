#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod guest;
mod parse;
mod score;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_score;
