#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod argv;
mod exec;
mod guest;
mod names;
mod plan;
mod zip_bytes;
mod zip_locate;
mod zip_safety;

#[cfg(test)]
mod tests;
