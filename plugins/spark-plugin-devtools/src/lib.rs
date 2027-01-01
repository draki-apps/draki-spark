#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod clock;
mod codec;
mod color;
mod commands;
mod hits;

#[cfg(target_arch = "wasm32")]
mod guest;

#[cfg(test)]
mod tests;
