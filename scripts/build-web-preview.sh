#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${SPARK_WASM_OUT_DIR:-$ROOT_DIR/website/public/wasm-preview}"
PROFILE="${SPARK_WASM_PROFILE:-wasm-release}"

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

render_host_html() {
  cat <<'EOF'
<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <meta name="color-scheme" content="dark light" />
    <title>Spark — Live GPUI 0.3 WebAssembly Preview</title>
    <style>
      html, body {
        margin: 0;
        padding: 0;
        width: 100%;
        height: 100%;
        overflow: hidden;
        background: #090b10;
        color: #f4f4f6;
        font-family: ui-sans-serif, system-ui, -apple-system, sans-serif;
      }
      #spark-boot {
        position: fixed;
        inset: 0;
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 12px;
        background: #090b10;
        z-index: 20;
        transition: opacity 220ms ease;
      }
      #spark-boot.hidden {
        opacity: 0;
        pointer-events: none;
      }
      .spinner {
        width: 24px;
        height: 24px;
        border-radius: 9999px;
        border: 2px solid rgba(255, 255, 255, 0.14);
        border-top-color: #2b8cff;
        animation: spin 750ms linear infinite;
      }
      @keyframes spin {
        to { transform: rotate(360deg); }
      }
      .status-title {
        font-size: 13px;
        font-weight: 600;
        letter-spacing: -0.01em;
      }
      .status-sub {
        font-size: 12px;
        color: #9ca3af;
        font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
      }
      .error-box {
        max-width: 460px;
        padding: 16px 18px;
        border-radius: 12px;
        border: 1px solid rgba(43, 140, 255, 0.35);
        background: rgba(43, 140, 255, 0.1);
        font-size: 12px;
        line-height: 1.55;
        color: #dbeafe;
        text-align: left;
      }
    </style>
  </head>
  <body>
    <div id="spark-boot" role="status" aria-live="polite">
      <div class="spinner" aria-hidden="true"></div>
      <div class="status-title">Draki Spark · GPUI 0.3 WebAssembly</div>
      <div class="status-sub" id="spark-boot-sub">Initializing WebGPU / WebGL2 canvas...</div>
    </div>
    <script type="module">
      import init from './app.js';

      const bootEl = document.getElementById('spark-boot');
      const subEl = document.getElementById('spark-boot-sub');
      let settled = false;

      const observer = new MutationObserver(() => {
        const canvas = document.querySelector('canvas');
        if (canvas) {
          observer.disconnect();
          requestAnimationFrame(() => requestAnimationFrame(notifyReady));
        }
      });

      const notifyReady = () => {
        if (settled) return;
        settled = true;
        observer.disconnect();
        if (bootEl && !bootEl.classList.contains('hidden')) {
          bootEl.classList.add('hidden');
          setTimeout(() => bootEl.remove(), 260);
        }
        window.parent?.postMessage({ type: 'spark-wasm-ready' }, '*');
      };

      const showError = (err) => {
        if (settled) return;
        settled = true;
        observer.disconnect();
        const msg = err instanceof Error ? err.message : String(err);
        if (bootEl) {
          bootEl.innerHTML =
            '<div class="error-box"><strong>Unable to start Spark GPUI WASM preview</strong><br/><br/>' +
            msg.replace(/[<>&]/g, (c) => ({ '<': '&lt;', '>': '&gt;', '&': '&amp;' }[c])) +
            '<br/><br/>This live GPU preview requires WebGPU or WebGL2 enabled in your browser.</div>';
        }
        window.parent?.postMessage({ type: 'spark-wasm-error', message: msg }, '*');
      };

      observer.observe(document.body, { childList: true, subtree: true });

      window.addEventListener('error', (ev) => {
        if (settled) return;
        showError(ev.error || ev.message || 'Runtime error during WASM initialization');
      });

      window.addEventListener('unhandledrejection', (ev) => {
        if (settled) return;
        showError(ev.reason || 'Unhandled rejection during WASM initialization');
      });

      try {
        if (subEl) subEl.textContent = 'Downloading & compiling Spark WebAssembly module...';
        await init();
        if (document.querySelector('canvas')) {
          requestAnimationFrame(() => requestAnimationFrame(notifyReady));
        }
      } catch (err) {
        showError(err);
      }
    </script>
  </body>
</html>
EOF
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

render_host_html >"$OUT_DIR/index.html"
ls -lh "$OUT_DIR/app_bg.wasm" "$OUT_DIR/app.js" "$OUT_DIR/index.html"
