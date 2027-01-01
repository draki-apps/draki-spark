#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod clean;
mod guest;
mod inline;
mod items;
mod markdown;
mod render;
mod scan;
mod text;

#[cfg(test)]
mod tests;
