#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod format;
mod guest;
mod items;
mod tokenize;

#[cfg(test)]
mod tests;
