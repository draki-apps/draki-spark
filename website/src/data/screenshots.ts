export interface ScreenshotAssetPair {
  webp: string;
  png: string;
  width: number;
  height: number;
}

export interface NativeScreenshotItem {
  id:
    | 'launcher-home'
    | 'context-switcher'
    | 'split-preview-drawer'
    | 'settings-sync-zh'
    | 'help-unified';
  tabLabel: string;
  shortLabel: string;
  badge: string;
  headline: string;
  caption: string;
  altLight?: string;
  altDark: string;
  chips: string[];
  shortcutHint: string;
  dark: ScreenshotAssetPair;
  light?: ScreenshotAssetPair;
}

export interface NativeShowcaseCopy {
  nativeBadge: string;
  webBadge: string;
  toolbarMeta: string;
  themeGroupLabel: string;
  lightLabel: string;
  darkLabel: string;
  dualThemeTag: string;
  darkOnlyTag: string;
  darkOnlyNotice: string;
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

export const NATIVE_SHOWCASE_COPY: NativeShowcaseCopy = {
  nativeBadge: 'Real Native macOS GPUI Capture',
  webBadge: 'Interactive Web Preview',
  toolbarMeta: 'GPUI 0.3 · Metal · 100% Native Desktop',
  themeGroupLabel: 'Screenshot appearance',
  lightLabel: 'Light',
  darkLabel: 'Dark',
  dualThemeTag: 'Light & Dark',
  darkOnlyTag: 'Dark Capture',
  darkOnlyNotice:
    'Captured in Dark Mode — switch to Launcher or Stacked Switcher to compare Light & Dark pairs.',
  zoomLabel: 'Zoom',
  closeLabel: 'Close (Esc)',
  prevLabel: 'Previous native screenshot',
  nextLabel: 'Next native screenshot',
  jumpToWebLabel: 'Interactive Web Preview ↓',
  keyboardHint: '← / → switch views · Click image to zoom',
  captureCountLabel: '7 real native captures · Light & Dark',
  comparisonEyebrow: 'INTERACTIVE WEB PREVIEW · WASM32 BROWSER SANDBOX',
  comparisonTitle: 'Try the live Rust core right in your browser',
  comparisonBody:
    'The native captures above show the real macOS GPUI desktop binary (OS vibrancy, 64×64 native app icons, Keychain sync, and system integrations). Below is our pure-Rust WebAssembly sandbox running Pinyin frecency, Quick Notes, Quick AI, Numbat math, and WCAG contrast live on WebGPU / WebGL2.',
  nativeVsWebNativePill: 'Above: Real Native macOS GPUI Capture',
  nativeVsWebSandboxPill: 'Below: Interactive Web Preview (WASM)',
};

export const NATIVE_SCREENSHOTS: NativeScreenshotItem[] = [
  {
    id: 'launcher-home',
    tabLabel: 'Native Glass Launcher',
    shortLabel: 'Launcher',
    badge: 'Light & Dark · Metal GPUI',
    headline: '0ms local search, OS app icons & keyboard action bar',
    caption:
      'Authentic macOS GPUI 0.3 window rendering crisp native typography, 64×64 OS icon cache, live INSERT mode status, filesystem breadcrumb bar, and 16 instant quick actions (⌘K, ⌥1, ⌥2).',
    altLight:
      'Real native macOS GPUI Spark launcher in Light Mode showing instant app search, core tools, path breadcrumbs, and quick action shortcuts',
    altDark:
      'Real native macOS GPUI Spark launcher in Dark Mode showing instant app search, core tools, path breadcrumbs, and quick action shortcuts',
    chips: ['0ms Frecency', '64×64 OS Icons', '⌘K · ⌥1..2'],
    shortcutHint: '⌘Space · ⌘K Actions',
    light: {
      webp: '/screenshots/launcher-home-light.webp',
      png: '/screenshots/launcher-home-light.png',
      width: 780,
      height: 540,
    },
    dark: {
      webp: '/screenshots/launcher-home-dark.webp',
      png: '/screenshots/launcher-home-dark.png',
      width: 780,
      height: 540,
    },
  },
  {
    id: 'context-switcher',
    tabLabel: '3-Layer Stacked Switcher',
    shortLabel: 'Context Ring',
    badge: 'Light & Dark · Tab ⇄ Ring',
    headline: 'Cycle Files ⇄ Live Grep ⇄ Package Registry in place',
    caption:
      'Scoped to ~/projects/spark with regex and case flags (Aa, \\b, .*, .git), the 3-layer stacked context pill switches sibling tools via Tab while highlighting Rust code matches alongside Quick Look (⌘Y).',
    altLight:
      'Real native macOS GPUI Spark 3-layer stacked context switcher in Light Mode running Live Grep with inline Rust syntax preview',
    altDark:
      'Real native macOS GPUI Spark 3-layer stacked context switcher in Dark Mode running Live Grep with inline Rust syntax preview',
    chips: ['Tab ⇄ 4 Tools', 'Live Grep (rg)', 'Quick Look · ⌘Y'],
    shortcutHint: 'Tab ⇄ · ⌘Y Quick Look',
    light: {
      webp: '/screenshots/context-switcher-light.webp',
      png: '/screenshots/context-switcher-light.png',
      width: 780,
      height: 540,
    },
    dark: {
      webp: '/screenshots/context-switcher-dark.webp',
      png: '/screenshots/context-switcher-dark.png',
      width: 780,
      height: 540,
    },
  },
  {
    id: 'split-preview-drawer',
    tabLabel: 'Split Preview & ⌘K Drawer',
    shortLabel: '⌘K Actions',
    badge: 'Dark Capture · ⌘K Popover',
    headline: 'Rendered Markdown split view with filterable ⌘K actions',
    caption:
      'Navigate workspace files with live Markdown and code rendering on the right, then summon the ⌘K Action Drawer to filter Reveal in Finder (⌘R), Open in VS Code (⌥2), Copy Path (⇧⌘C), Compress, SHA-256, or Pin to Mark.',
    altDark:
      'Real native macOS GPUI Spark file browser with Markdown split preview and open Cmd+K filterable Actions drawer',
    chips: ['Split Markdown', '⌘K Filterable Drawer', '⌥1..8 Shortcuts'],
    shortcutHint: '⌘K · ⌘R · ⇧⌘C · ⌥1..8',
    dark: {
      webp: '/screenshots/split-preview-drawer-dark.webp',
      png: '/screenshots/split-preview-drawer-dark.png',
      width: 780,
      height: 540,
    },
  },
  {
    id: 'settings-sync-zh',
    tabLabel: 'Settings & WebDAV Sync',
    shortLabel: 'WebDAV & i18n',
    badge: '简体中文 UI · Keychain HTTPS',
    headline: 'External locales/*.json i18n & ciphertext WebDAV sync',
    caption:
      'Native GPUI Settings window localized via external locales/zh-CN.json catalog: manage 38 plugins, snippets, quicklinks, marks, and HTTPS WebDAV sync where totp_vault.enc.json syncs exclusively as encrypted ciphertext.',
    altDark:
      'Real native macOS GPUI Spark Settings window in Simplified Chinese showing HTTPS WebDAV configuration and encrypted TOTP vault sync',
    chips: ['locales/zh-CN.json', 'totp_vault.enc.json', 'HTTPS Keychain'],
    shortcutHint: '⌘, Settings · Esc Auto-Save',
    dark: {
      webp: '/screenshots/settings-sync-zh-dark.webp',
      png: '/screenshots/settings-sync-zh-dark.png',
      width: 760,
      height: 520,
    },
  },
  {
    id: 'help-unified',
    tabLabel: 'Unified Offline MDX Help',
    shortLabel: 'Offline Help',
    badge: 'Dark Capture · Offline MDX',
    headline: 'Built-in zero-network MDX guides inside Settings',
    caption:
      'Every built-in command and WASM plugin ships with rich offline MDX documentation—complete with trigger badges, 3-OS context capture details, and one-click copyable syntax examples.',
    altDark:
      'Real native macOS GPUI Spark unified Help Center rendering offline MDX documentation for Live Grep with copyable syntax block',
    chips: ['Offline MDX Docs', '1-Click Copy Syntax', '3-OS Context Notes'],
    shortcutHint: '45+ Bundled MDX Guides',
    dark: {
      webp: '/screenshots/help-unified-dark.webp',
      png: '/screenshots/help-unified-dark.png',
      width: 760,
      height: 520,
    },
  },
];
