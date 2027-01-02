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

| Component             | Real Rust Crate                                | Role in Browser Preview                                                              |
| --------------------- | ---------------------------------------------- | ------------------------------------------------------------------------------------ |
| UI Renderer           | `gpui = "=0.3.0"` + `draki-gpui-core`          | Single-threaded WebGPU/WebGL2 canvas (no COOP/COEP headers required on GitHub Pages) |
| Fuzzy & Pinyin Search | `nucleo-matcher` + `spark-core/src/pinyin.bin` | Sub-millisecond fuzzy + 20,992-character Mandarin pinyin matching                    |
| Calculator & Units    | `numbat`                                       | Inline math, physics units, and binary conversions (`100 km to miles`, `2^16`)       |
| Cryptography          | `crown`                                        | Single-pass SHA-256, MD5, SHA-1, SHA-512, BLAKE2b-256, SM3 & Base64                  |
| QR Code Engine        | `qrcode`                                       | Pure-Rust QR matrix synced to the simulated active browser tab                       |
| Embedded Fonts        | `@fontsource/geist` + `@fontsource/geist-mono` | Bundled directly into GPUI's font database at codegen time                           |

## Rebuilding Locally

```bash
# Compile spark-web-preview to website/public/wasm-preview/
just build-web-preview

# Run Astro dev server with live WASM preview
pnpm --dir website dev
```
