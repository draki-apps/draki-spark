#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod guest;
mod limits;
mod ops;
mod pdf;
mod warp;

#[cfg(test)]
mod tests;
