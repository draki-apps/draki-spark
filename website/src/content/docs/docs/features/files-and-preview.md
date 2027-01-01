---
title: Files, Rich Preview & Archives
description: Flush split-pane file browser, clickable breadcrumbs, cross-platform thumbnails, Quick Look, document scanning, File Buffer trash, and ZIP-bomb safe archives.
---

Type `/`, `~`, or `C:\` (or summon Spark while Finder, Windows File Explorer, or
GNOME Files has items selected) to enter the split-pane file browser.

## Split Preview & Breadcrumbs

- **Clickable Path Bar**: Navigate `~ › projects › spark › Cargo.toml` by
  clicking any parent segment, or press `Tab` to cycle directory tools (`Files`
  → `rg` → `crate` / `npm`).
- **Live Split Preview**:
  - **Code & Text**: Syntax-highlighted source preview (`syntect`) with
    truncation indicators.
  - **Images & Shell Thumbnails**: Direct GPUI rendering for PNG, JPEG, WebP,
    GIF, and BMP, plus native thumbnails for SVG, HEIC, TIFF, AVIF, PSD, and
    ICNS via Quick Look / ImageIO on **macOS**, `IShellItemImageFactory` COM
    shell thumbnails on **Windows**, and the Freedesktop thumbnail cache
    (`~/.cache/thumbnails`) + `rsvg-convert` / `gdk-pixbuf-thumbnailer` on
    **Linux (GNOME)**.
  - **PDF**: Multi-page rendering (`‹ Page N / M ›`) via PDFKit on **macOS**,
    `IShellItemImageFactory` page-1 thumbnails + PDF rasterization on
    **Windows**, and `pdftoppm` (`mutool` / Freedesktop cache fallback) on
    **Linux**.
  - **Fonts**: `.ttf`, `.otf`, and `.ttc` render cached 1024×720 specimen
    previews (including CJK glyph samples).
  - **Office & EPUB**: Pure-Rust text extraction on Windows/Linux and Quick Look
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

## Document Scan, PDF & File Buffer (`buf`)

- **`img` (Image Tools)**: Perspective quad detection + homography dewarp +
  paper whitening, red-seal ink removal, batch JPEG/WebP/PNG conversion, 1920px
  resize, EXIF/GPS strip, and pure-Rust multi-image A4 PDF export.
- **`pdf` (PDF Tools)**: Merge multiple selected PDFs, extract text (with
  automatic offline OCR fallback on scanned PDFs), and export page ranges
  (`1-3,5`) to PNGs.
- **`buf` (64-Item File Buffer)**: Stage files and folders across directories
  with `Cmd+Shift+B` / `Alt+B`, then batch **Copy/Short Paths**, **Open All**,
  **Open in VS Code**, **Reveal All** (`Finder`, `explorer.exe /select,`, or
  `org.freedesktop.FileManager1.ShowItems`), **Compress to Zip**, **Copy / Move
  to Active Folder**, or **Move to Trash** (Finder Trash on macOS, **Recycle
  Bin** on Windows, and `gio trash` / XDG Trash on Linux).
