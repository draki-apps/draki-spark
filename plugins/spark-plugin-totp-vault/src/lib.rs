#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod actions;
mod crypto;
mod guest;
mod passwords;
mod totp;

#[cfg(test)]
mod tests;
