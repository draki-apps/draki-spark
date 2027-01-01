---
title: Files, Rich Preview & Archives
description: Flush split-pane file browser, clickable breadcrumbs, cross-platform rich previews, Quick Look, document scanning, and ZIP-bomb safe archives.
---

Type `/` or `~` (or summon Spark while Finder has files selected) to enter the
split-pane file browser.

## Split Preview & Breadcrumbs

- **Clickable Path Bar**: Navigate `~ › projects › spark › Cargo.toml` by
  clicking any parent segment.
- **Live Split Preview**:
  - **Code & Text**: Syntax-highlighted source preview with truncation
    indicators.
  - **Images**: Direct GPUI rendering for PNG, JPEG, WebP, GIF, BMP; macOS Quick
    Look / ImageIO thumbnails for HEIC, TIFF, AVIF, PSD, ICNS, SVG.
  - **PDF**: Multi-page rendering (`‹ Page N / M ›`) via PDFKit on macOS and
    cross-platform fallbacks on Linux/Windows.
  - **Fonts**: `.ttf`, `.otf`, and `.ttc` render cached 1024×720 specimen
    previews (including CJK glyph samples).
  - **Office & EPUB**: Pure-Rust text extraction on Linux/Windows and Quick Look
    thumbnails on macOS.
  - **ZIP Archives**: Read-only central-directory listing (folders first, up to
    60 items) without decompressing a single byte.
  - **Native Quick Look**: Press `Cmd+Y` on macOS to open `QLPreviewPanel`
    without dismissing Spark.

## Bomb & Zip-Slip Protection

Spark defends both previewing and extraction before inflating any archive or
decoding large images:

- **Images**: Files over 32 MiB or 64 megapixels are skipped before full decode.
- **ZIP Preview**: Stops at 4 MiB central directory / 4,096 entries and flags
  suspected bombs.
- **ZIP Extraction (`zip`)**: Inspects EOCD (including ZIP64) and central
  directory before running extractors — rejects `> 50,000` entries, `> 16 MiB`
  central directory, `> 2 GiB` declared uncompressed size, `> 100:1` compression
  ratio above 64 MiB, Unix symlinks/special files, and `../` / absolute /
  drive-prefix **Zip-Slip** paths.

## Document Scan, PDF & File Buffer

- **`img` (Image & Scan Studio)**: Perspective quad detection + homography
  warp + paper whitening, red-seal ink removal, batch JPEG/WebP/PNG conversion,
  1920px resize, EXIF/GPS strip, and pure-Rust multi-image A4 PDF export.
- **`pdf` (PDF Toolkit)**: Merge multiple selected PDFs, extract text (with
  automatic offline OCR fallback on scanned PDFs), and export page ranges
  (`1-3,5`) to PNGs.
- **`buf` (File Buffer)**: Stage files across directories with `Cmd+Shift+B` /
  `Alt+B` and run batch copy, compress, merge, or convert actions.
