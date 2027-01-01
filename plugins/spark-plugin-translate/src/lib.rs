#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod hits;
mod parse;
mod query;

#[cfg(target_arch = "wasm32")]
mod guest;

#[cfg(test)]
mod tests;
