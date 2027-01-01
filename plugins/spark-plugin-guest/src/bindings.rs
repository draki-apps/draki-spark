#![allow(clippy::all)]

//! Generates `draki:spark-plugin@0.2.0` types for every target.
//!
//! `wit-bindgen::generate!` is not cfg-gated: native `cargo test` uses the same
//! records as `wasm32-wasip2`. The raw export macro is only invoked from
//! [`crate::export_spark_plugin`] on `wasm32`.

wit_bindgen::generate!({
    path: "../../crates/spark-plugin-host/wit",
    world: "spark-plugin",
    pub_export_macro: true,
    export_macro_name: "export_spark_plugin_raw",
    default_bindings_module: "$crate::bindings",
    generate_unused_types: true,
});
