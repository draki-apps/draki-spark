#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod convert;
mod guest;
mod items;
mod names;
mod parse;
mod wcag;

#[cfg(test)]
mod tests;
