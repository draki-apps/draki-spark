#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${SPARK_WASM_OUT_DIR:-$ROOT_DIR/website/public/wasm-preview}"
PROFILE="${SPARK_WASM_PROFILE:-wasm-release}"
HOST_HTML_SRC="$ROOT_DIR/crates/spark-web-preview/host.html"

resolve_target_dir() {
  printf '%s\n' "${CARGO_TARGET_DIR:-$ROOT_DIR/target}"
}

resolve_profile_dir() {
  case "$1" in
    dev|test) printf 'debug\n' ;;
    bench) printf 'release\n' ;;
    *) printf '%s\n' "$1" ;;
  esac
}

cd "$ROOT_DIR"

if ! command -v wasm-bindgen >/dev/null 2>&1; then
  echo "error: wasm-bindgen CLI not found on PATH. Install via: cargo install --locked wasm-bindgen-cli --version 0.2.131" >&2
  exit 1
fi

if ! command -v draki >/dev/null 2>&1; then
  echo "error: draki CLI not found on PATH. Install via mise or cargo." >&2
  exit 1
fi

if [ ! -f "$HOST_HTML_SRC" ]; then
  echo "error: missing host HTML template at $HOST_HTML_SRC" >&2
  exit 1
fi

echo "==> Running Draki TSX -> GPUI Rust codegen for spark-web-preview"
draki build --codegen-only --config crates/spark-web-preview/draki.json

echo "==> Compiling spark-web-preview (wasm32-unknown-unknown, profile=$PROFILE)"
cargo build \
  --target wasm32-unknown-unknown \
  --profile "$PROFILE" \
  --lib \
  -p spark-web-preview

TARGET_DIR="$(resolve_target_dir)"
PROFILE_DIR="$(resolve_profile_dir "$PROFILE")"
WASM_SRC="$TARGET_DIR/wasm32-unknown-unknown/$PROFILE_DIR/spark_web_preview.wasm"

if [ ! -f "$WASM_SRC" ]; then
  echo "error: expected compiled wasm binary at $WASM_SRC" >&2
  exit 1
fi

rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR"

echo "==> Running wasm-bindgen -> $OUT_DIR"
wasm-bindgen \
  --target web \
  --no-typescript \
  --out-dir "$OUT_DIR" \
  --out-name app \
  "$WASM_SRC"

if [ "${SPARK_WASM_OPT:-0}" = "1" ] && command -v wasm-opt >/dev/null 2>&1; then
  echo "==> Optimizing app_bg.wasm with wasm-opt -Oz"
  wasm-opt -Oz \
    --enable-bulk-memory \
    --enable-sign-ext \
    --enable-nontrapping-float-to-int \
    --enable-reference-types \
    -o "$OUT_DIR/app_bg.wasm" "$OUT_DIR/app_bg.wasm"
fi

cp "$HOST_HTML_SRC" "$OUT_DIR/index.html"
ls -lh "$OUT_DIR/app_bg.wasm" "$OUT_DIR/app.js" "$OUT_DIR/index.html"
