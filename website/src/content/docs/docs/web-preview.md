---
title: GPUI 0.3 Browser Sandbox
description: How Spark compiles its Draki TSX UI and pure-Rust domain engines to wasm32-unknown-unknown for GitHub Pages.
---

The interactive Spark preview on this site is not a JavaScript mock. It is a
real Rust crate (`crates/spark-web-preview`) built with **Draki 0.3.0** and
**GPUI 0.3** (`gpui_platform_web`), compiled ahead-of-time to
`wasm32-unknown-unknown` and rendered directly on **WebGPU / WebGL2**.

- **[Open Interactive Sandbox Page →](../../preview/)**
- **[Launch Fullscreen GPUI WASM Canvas ↗](../../wasm-preview/index.html)**

## What Compiles to WebAssembly

| Component                   | Real Rust Crate                                | Role in Browser Preview                                                                               |
| --------------------------- | ---------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| UI & Flat Context Strip     | `gpui = "=0.3.0"` + `draki-gpui-core`          | WebGPU/WebGL2 canvas + flat single-row `Tab ⇄` sibling context switcher (no COOP/COEP headers needed) |
| Fuzzy, Pinyin & Frecency    | `nucleo-matcher` + `spark-core/src/pinyin.bin` | 0ms fuzzy + 20,992-character Mandarin Pinyin matching (`wx`, `bj`, `llq`) + 2-launch latches          |
| Quick Notes & `#tag` Filter | `spark-web-preview::engine::notes`             | Interactive `note`, `note #work`, and `note ship v0.4` Markdown scratchpad capture & preview          |
| Quick AI (BYOK + Ollama)    | `spark-web-preview::engine::ai`                | Interactive `gpt summarize`, `gpt fix`, and `@ollama` local vs Keychain BYOK model routing            |
| Calculator & Units          | `numbat`                                       | Inline math, `= 128 * 4`, physics units, and binary conversions (`100 km to miles`, `2^16`)           |
| Color & WCAG 2.1 Contrast   | `spark-web-preview::engine::contrast`          | HEX/RGB/HSL/OKLCH swatches + WCAG 2.1 AA/AAA luminance contrast (`#1e293b vs #ffffff`)                |
| Cryptography & QR           | `crown` + `qrcode`                             | Single-pass SHA-256, MD5, SHA-1, SHA-512, BLAKE2b-256, SM3, Base64 & pure-Rust QR matrices            |
| Embedded Fonts              | `@fontsource/geist` + `@fontsource/geist-mono` | Bundled directly into GPUI's font database at codegen time                                            |

## Rebuilding Locally

```bash
# Compile spark-web-preview to website/public/wasm-preview/
just build-web-preview

# Run Astro dev server with live WASM preview
pnpm --dir website dev
```
