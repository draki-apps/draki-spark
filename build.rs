fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if !(std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")) {
        return;
    }
    // Reserve a 16 MiB main-thread stack on Windows MSVC (default is 1 MiB)
    // so unoptimized GPUI debug views and deeply nested renders never hit
    // STATUS_STACK_OVERFLOW.
    println!("cargo:rustc-link-arg-bin=spark=/STACK:16777216");
}
