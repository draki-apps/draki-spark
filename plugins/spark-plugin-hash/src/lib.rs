#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod blake_link;
mod codec;
mod digest;
mod guest;
mod items;
mod rows;

#[cfg(test)]
mod tests;
