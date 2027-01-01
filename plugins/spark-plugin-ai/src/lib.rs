//! Data-only AI session launcher for ChatGPT, Grok, Claude, Gemini, and Perplexity.
//!
//! Ranking, model selection, and URL building are pure Rust so they can be tested on the host.
//! WIT bindings are compiled only for `wasm32-wasip2`.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod items;
mod model;
mod query;

#[cfg(target_arch = "wasm32")]
mod bindings;

#[cfg(test)]
mod tests;
