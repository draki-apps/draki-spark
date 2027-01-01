#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use spark_plugin_guest as _;

mod catalog;
mod search;

#[cfg(target_arch = "wasm32")]
mod guest;

#[cfg(test)]
mod tests;

pub(crate) struct Emoji {
    pub glyph: &'static str,
    pub name: &'static str,
    pub popularity: u16,
    pub keywords: &'static [&'static str],
}
