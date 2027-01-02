#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod clock;
mod codec;
mod color;
mod commands;
mod guest;
mod hits;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_intents;
