set shell := ["bash", "-euo", "pipefail", "-c"]
set windows-shell := ["bash", "-euo", "pipefail", "-c"]

# Compile TSX views into native GPUI Rust
codegen:
    draki build --codegen-only
    draki build --codegen-only --config crates/spark-web-preview/draki.json

# Compile the browser GPUI 0.3 WebAssembly preview bundle
build-web-preview:
    bash scripts/build-web-preview.sh

# Typecheck and build the Astro + Starlight + GPUI WASM website
build-website: build-web-preview
    pnpm --dir website check
    pnpm --dir website build

# Build all bundled wasm32-wasip2 plugins
[script("bash")]
build-wasm:
    set -euo pipefail
    cargo build --manifest-path plugins/Cargo.toml --workspace --exclude spark-plugin-guest --target wasm32-wasip2 --release

# Native tests, clippy, and wasm32-wasip2 release builds for bundled plugins
[script("bash")]
test-wasm:
    set -euo pipefail
    cargo fmt --manifest-path plugins/Cargo.toml --all -- --check
    cargo test --manifest-path plugins/Cargo.toml --workspace
    cargo clippy --manifest-path plugins/Cargo.toml --workspace --all-targets -- -D warnings
    cargo clippy --manifest-path plugins/Cargo.toml --workspace --exclude spark-plugin-guest --target wasm32-wasip2 -- -D warnings
    cargo build --manifest-path plugins/Cargo.toml --workspace --exclude spark-plugin-guest --target wasm32-wasip2 --release

# Codegen and run workspace tests
test-rust: codegen
    cargo test --workspace

# Codegen and run workspace clippy
clippy: codegen
    cargo clippy --workspace --all-targets -- -D warnings

# Check Rust formatting
fmt-check:
    cargo fmt --all -- --check

# Verify BDD scenarios belong to exactly one CI shard
check-bdd-shards:
    python3 scripts/check-bdd-shards.py

# Run one BDD shard
bdd-shard shard *args:
    python3 tests/bdd/scripts/run_bdd.py --shard "{{ shard }}" {{ args }}

# Run the BDD suite
test-bdd *args:
    python3 tests/bdd/scripts/run_bdd.py {{ args }}
