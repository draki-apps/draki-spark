#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod guest;
mod items;
mod store;

#[cfg(test)]
mod tests;
