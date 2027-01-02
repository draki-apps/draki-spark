#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod cache;
mod cargo_scan;
mod cargo_table;
mod guest;
mod http_api;
mod manifest;
mod npm_scan;
mod query;
mod toml_lex;

#[cfg(test)]
mod tests;
