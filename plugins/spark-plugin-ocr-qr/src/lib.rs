#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod decode;
mod guest;
mod route;

#[cfg(test)]
mod tests;
