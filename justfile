set shell := ["bash", "-euo", "pipefail", "-c"]
set windows-shell := ["bash", "-euo", "pipefail", "-c"]

# Allow <Image handle={item.icon_path}> inside result rows
patch-image-handle:
    node scripts/patch-draki-image-handle.mjs

# Allow padding and gap on <ScrollArea> so result rows can be direct scroll children
patch-scroll-area:
    node scripts/patch-draki-scroll-area.mjs

# Compile TSX views into native GPUI Rust
codegen: patch-image-handle patch-scroll-area
    draki build --codegen-only
    node scripts/patch-results-scroll.mjs
    node scripts/patch-summon-refresh.mjs

# Build all bundled wasm32-wasip2 plugins
[script]
build-wasm:
    plugins=(github ai emoji devtools translate)
    for name in "${plugins[@]}"; do
      cargo build --manifest-path "plugins/spark-plugin-${name}/Cargo.toml" --target wasm32-wasip2 --release
    done

# Native tests, clippy, and wasm32-wasip2 release builds for bundled plugins
[script]
test-wasm:
    plugins=(github ai emoji devtools translate)
    for name in "${plugins[@]}"; do
      manifest="plugins/spark-plugin-${name}/Cargo.toml"
      cargo test --manifest-path "$manifest"
      cargo clippy --manifest-path "$manifest" --all-targets -- -D warnings
      cargo build --manifest-path "$manifest" --target wasm32-wasip2 --release
    done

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
bdd-shard shard:
    python3 tests/bdd/scripts/run_bdd.py --shard "{{ shard }}"

# Run the BDD suite
test-bdd *args:
    python3 tests/bdd/scripts/run_bdd.py {{ args }}
