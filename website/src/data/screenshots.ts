export interface ScreenshotAssetPair {
  webp: string;
  png: string;
  width: number;
  height: number;
}

export type NativeScreenshotId =
  | 'launcher-home'
  | 'marks'
  | 'leap-active'
  | 'file-preview-pdf'
  | 'split-preview-drawer'
  | 'context-switcher';

export interface NativeScreenshotItem {
  id: NativeScreenshotId;
  tabLabel: string;
  shortLabel: string;
  badge: string;
  headline: string;
  caption: string;
  altLight: string;
  altDark: string;
  chips: string[];
  shortcutHint: string;
  width: number;
  height: number;
  lightWebp: string;
  lightPng: string;
  darkWebp: string;
  darkPng: string;
  light: ScreenshotAssetPair;
  dark: ScreenshotAssetPair;
}

export interface NativeShowcaseCopy {
  nativeBadge: string;
  webBadge: string;
  toolbarMeta: string;
  themeGroupLabel: string;
  lightLabel: string;
  splitLabel: string;
  darkLabel: string;
  dualThemeTag: string;
  sliderAriaLabel: string;
  dragHintLabel: string;
  zoomLabel: string;
  closeLabel: string;
  prevLabel: string;
  nextLabel: string;
  jumpToWebLabel: string;
  keyboardHint: string;
  captureCountLabel: string;
  comparisonEyebrow: string;
  comparisonTitle: string;
  comparisonBody: string;
  nativeVsWebNativePill: string;
  nativeVsWebSandboxPill: string;
}

interface RawScreenshotInit {
  id: NativeScreenshotId;
  tabLabel: string;
  shortLabel: string;
  badge: string;
  headline: string;
  caption: string;
  altLight: string;
  altDark: string;
  chips: string[];
  shortcutHint: string;
  lightWebp: string;
  lightPng: string;
  darkWebp: string;
  darkPng: string;
}

export function createScreenshotItem(
  init: RawScreenshotInit,
): NativeScreenshotItem {
  const width = 780;
  const height = 540;
  return {
    ...init,
    width,
    height,
    light: {
      webp: init.lightWebp,
      png: init.lightPng,
      width,
      height,
    },
    dark: {
      webp: init.darkWebp,
      png: init.darkPng,
      width,
      height,
    },
  };
}

export const NATIVE_SHOWCASE_COPY: NativeShowcaseCopy = {
  nativeBadge: 'Real Native macOS GPUI Capture',
  webBadge: 'Interactive Web Preview',
  toolbarMeta: 'GPUI 0.3 · Metal',
  themeGroupLabel: 'Light and Dark split comparison presets',
  lightLabel: 'Light',
  splitLabel: 'Split',
  darkLabel: 'Dark',
  dualThemeTag: 'Light ↔ Dark · 780×540',
  sliderAriaLabel: 'Drag diagonal divider to compare Light and Dark mode',
  dragHintLabel: 'Drag diagonal split',
  zoomLabel: 'Zoom',
  closeLabel: 'Close (Esc)',
  prevLabel: 'Previous native screenshot',
  nextLabel: 'Next native screenshot',
  jumpToWebLabel: 'Interactive Web Preview ↓',
  keyboardHint: 'Drag slash or ← / → to compare',
  captureCountLabel: '12 native English captures · 6 Light & Dark pairs',
  comparisonEyebrow: 'INTERACTIVE WEB PREVIEW · WASM32 BROWSER SANDBOX',
  comparisonTitle: 'Try the live Rust core right in your browser',
  comparisonBody:
    "The native captures above show the real macOS GPUI desktop binary (OS vibrancy, 64×64 native app icons, 'a–'z single-key Marks, Leap keyboard navigation, off-main-thread PDF preview, and flat Tab ⇄ tool switching). Below is our pure-Rust WebAssembly sandbox running Pinyin frecency, Quick Notes, Quick AI, Numbat math, and WCAG contrast live on WebGPU / WebGL2.",
  nativeVsWebNativePill: 'Above: Real Native macOS GPUI Capture',
  nativeVsWebSandboxPill: 'Below: Interactive Web Preview (WASM)',
};

export const NATIVE_SCREENSHOTS: NativeScreenshotItem[] = [
  createScreenshotItem({
    id: 'launcher-home',
    tabLabel: 'Launcher Home',
    shortLabel: 'Launcher',
    badge: 'Light ↔ Dark · Metal GPUI',
    headline: '0ms local search, OS app icons & keyboard action bar',
    caption:
      'Authentic macOS GPUI 0.3 window rendering crisp native typography, 64×64 OS icon cache, live INSERT mode status, filesystem breadcrumb bar, and 16 instant quick actions (⌘K, ⌥1, ⌥2).',
    altLight:
      'Real native macOS GPUI Spark launcher home in Light Mode showing instant app search, core tools, path breadcrumbs, and quick action shortcuts',
    altDark:
      'Real native macOS GPUI Spark launcher home in Dark Mode showing instant app search, core tools, path breadcrumbs, and quick action shortcuts',
    chips: ['0ms Frecency', '64×64 OS Icons', '⌘K · ⌥1..2'],
    shortcutHint: '⌘Space · ⌘K Actions',
    lightWebp: '/screenshots/launcher-home-light.webp',
    lightPng: '/screenshots/launcher-home-light.png',
    darkWebp: '/screenshots/launcher-home-dark.webp',
    darkPng: '/screenshots/launcher-home-dark.png',
  }),
  createScreenshotItem({
    id: 'marks',
    tabLabel: "Marks ('a–z)",
    shortLabel: 'Marks',
    badge: "Light ↔ Dark · Global Marks 'a–z",
    headline:
      "Single-keystroke 'a–'z instant jump to pinned files, folders & apps",
    caption:
      "Pin high-traffic files, project folders, and desktop apps with m + a–z, then press 'a–'z from anywhere in Spark to teleport straight to architecture.md, engine.rs, ~/projects/spark, or favorite apps in one keystroke.",
    altLight:
      "Real native macOS GPUI Spark Marks view in Light Mode showing 'a-'z single-keystroke global bookmarks for files, folders, and apps",
    altDark:
      "Real native macOS GPUI Spark Marks view in Dark Mode showing 'a-'z single-keystroke global bookmarks for files, folders, and apps",
    chips: ["'a–'z Instant Jump", 'Files · Folders · Apps', 'm + a–z Pin'],
    shortcutHint: "' + a–z Jump · m + a–z Pin · ⌫ Remove",
    lightWebp: '/screenshots/marks-light.webp',
    lightPng: '/screenshots/marks-light.png',
    darkWebp: '/screenshots/marks-dark.webp',
    darkPng: '/screenshots/marks-dark.png',
  }),
  createScreenshotItem({
    id: 'leap-active',
    tabLabel: 'Leap Active',
    shortLabel: 'Leap Mode',
    badge: 'Light ↔ Dark · Vim NORMAL Leap',
    headline: 'Single-keystroke row, preview & footer action jumps',
    caption:
      'Tap Esc to enter NORMAL Leap Mode: numbered badges (1–6) jump directly to workspace rows, letter badges (T, U, O, P, Z) target right-pane directory files, and A–G fire footer actions instantly.',
    altLight:
      'Real native macOS GPUI Spark in Light Mode with NORMAL Leap Mode active showing 1-6 row jump badges, T-Z directory preview badges, and A-G action keys',
    altDark:
      'Real native macOS GPUI Spark in Dark Mode with NORMAL Leap Mode active showing 1-6 row jump badges, T-Z directory preview badges, and A-G action keys',
    chips: ['Esc NORMAL Mode', '1–6 + T–Z Badges', 'A · S · D · F · G'],
    shortcutHint: 'Esc Leap · 1–6 Rows · A–G Actions',
    lightWebp: '/screenshots/leap-active-light.webp',
    lightPng: '/screenshots/leap-active-light.png',
    darkWebp: '/screenshots/leap-active-dark.webp',
    darkPng: '/screenshots/leap-active-dark.png',
  }),
  createScreenshotItem({
    id: 'file-preview-pdf',
    tabLabel: 'File Preview (PDF)',
    shortLabel: 'PDF Preview',
    badge: 'Light ↔ Dark · Native PDFKit',
    headline: 'Off-main-thread native PDF split preview & page stepping',
    caption:
      'Inspect multi-page PDF documents inline at full GPU clarity with instant page navigation (Page 1 / 3), native resolution readout (1024 × 640), and one-key Quick Look handoff (⌘Y) without leaving the keyboard.',
    altLight:
      'Real native macOS GPUI Spark in Light Mode rendering an inline native PDF split preview with page controls and Quick Look shortcut',
    altDark:
      'Real native macOS GPUI Spark in Dark Mode rendering an inline native PDF split preview with page controls and Quick Look shortcut',
    chips: ['Native PDF Preview', 'Page 1 / 3 Nav', 'Quick Look · ⌘Y'],
    shortcutHint: '⌘Y Quick Look · ‹ / › Pages',
    lightWebp: '/screenshots/file-preview-pdf-light.webp',
    lightPng: '/screenshots/file-preview-pdf-light.png',
    darkWebp: '/screenshots/file-preview-pdf-dark.webp',
    darkPng: '/screenshots/file-preview-pdf-dark.png',
  }),
  createScreenshotItem({
    id: 'split-preview-drawer',
    tabLabel: 'Split & ⌘K Drawer',
    shortLabel: '⌘K Actions',
    badge: 'Light ↔ Dark · Split Preview & ⌘K Drawer',
    headline: 'Rendered Markdown split view with filterable ⌘K actions',
    caption:
      'Browse workspace files with live Markdown and syntax rendering on the right, then summon the ⌘K Action Drawer to filter Reveal in Finder (⌘R), Open in VS Code (⌥2), Copy Path (⇧⌘C), Compress, SHA-256, or Pin to Mark.',
    altLight:
      'Real native macOS GPUI Spark in Light Mode showing file browser with Markdown split preview and open Cmd+K filterable Actions drawer',
    altDark:
      'Real native macOS GPUI Spark in Dark Mode showing file browser with Markdown split preview and open Cmd+K filterable Actions drawer',
    chips: ['Split Markdown', '⌘K Filterable Drawer', '⌥1..8 Shortcuts'],
    shortcutHint: '⌘K · ⌘R · ⇧⌘C · ⌥1..8',
    lightWebp: '/screenshots/split-preview-drawer-light.webp',
    lightPng: '/screenshots/split-preview-drawer-light.png',
    darkWebp: '/screenshots/split-preview-drawer-dark.webp',
    darkPng: '/screenshots/split-preview-drawer-dark.png',
  }),
  createScreenshotItem({
    id: 'context-switcher',
    tabLabel: 'Context Switcher',
    shortLabel: 'Tab Switcher',
    badge: 'Light ↔ Dark · Flat Tab ⇄ Strip',
    headline:
      'Flat single-row Tab pill strip cycling Files, Live Grep, Crates & npm',
    caption:
      'Scoped to ~/projects/spark with regex and case flags (Aa, \\b, .*, .git), the flat single-row Tab / Shift+Tab pill strip switches sibling tools in place while highlighting Rust code matches beside Quick Look (⌘Y).',
    altLight:
      'Real native macOS GPUI Spark flat single-row Tab context switcher in Light Mode running Live Grep with inline Rust syntax preview',
    altDark:
      'Real native macOS GPUI Spark flat single-row Tab context switcher in Dark Mode running Live Grep with inline Rust syntax preview',
    chips: ['Flat Tab ⇄ Strip', 'Live Grep (rg)', 'Quick Look · ⌘Y'],
    shortcutHint: 'Tab / ⇧Tab · ⌘Y Quick Look',
    lightWebp: '/screenshots/context-switcher-light.webp',
    lightPng: '/screenshots/context-switcher-light.png',
    darkWebp: '/screenshots/context-switcher-dark.webp',
    darkPng: '/screenshots/context-switcher-dark.png',
  }),
];
