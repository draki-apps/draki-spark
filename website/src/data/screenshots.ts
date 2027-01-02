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
  headline: string;
  altLight: string;
  altDark: string;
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
  showcaseHeading: string;
  themeGroupLabel: string;
  lightLabel: string;
  splitLabel: string;
  darkLabel: string;
  sliderAriaLabel: string;
  zoomLabel: string;
  closeLabel: string;
  prevLabel: string;
  nextLabel: string;
}

interface RawScreenshotInit {
  id: NativeScreenshotId;
  tabLabel: string;
  headline: string;
  altLight: string;
  altDark: string;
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
  showcaseHeading: 'Native macOS GPUI',
  themeGroupLabel: 'Theme view',
  lightLabel: 'Light',
  splitLabel: 'Split',
  darkLabel: 'Dark',
  sliderAriaLabel: 'Compare Light and Dark theme',
  zoomLabel: 'Expand screenshot',
  closeLabel: 'Close',
  prevLabel: 'Previous slide',
  nextLabel: 'Next slide',
};

export const NATIVE_SCREENSHOTS: NativeScreenshotItem[] = [
  createScreenshotItem({
    id: 'launcher-home',
    tabLabel: 'Launcher Home',
    headline: '0ms local search for apps, files, and actions',
    altLight:
      'Native macOS GPUI Spark launcher home in Light Mode showing app search and quick actions',
    altDark:
      'Native macOS GPUI Spark launcher home in Dark Mode showing app search and quick actions',
    lightWebp: '/screenshots/launcher-home-light.webp',
    lightPng: '/screenshots/launcher-home-light.png',
    darkWebp: '/screenshots/launcher-home-dark.webp',
    darkPng: '/screenshots/launcher-home-dark.png',
  }),
  createScreenshotItem({
    id: 'marks',
    tabLabel: "Marks 'a–z",
    headline: "Instant 'a–z jumps to pinned apps and files",
    altLight:
      "Native macOS GPUI Spark Marks view in Light Mode showing 'a-'z global bookmarks",
    altDark:
      "Native macOS GPUI Spark Marks view in Dark Mode showing 'a-'z global bookmarks",
    lightWebp: '/screenshots/marks-light.webp',
    lightPng: '/screenshots/marks-light.png',
    darkWebp: '/screenshots/marks-dark.webp',
    darkPng: '/screenshots/marks-dark.png',
  }),
  createScreenshotItem({
    id: 'leap-active',
    tabLabel: 'Leap Active',
    headline: 'One keystroke jumps to any row or action',
    altLight:
      'Native macOS GPUI Spark in Light Mode with Leap navigation badges active',
    altDark:
      'Native macOS GPUI Spark in Dark Mode with Leap navigation badges active',
    lightWebp: '/screenshots/leap-active-light.webp',
    lightPng: '/screenshots/leap-active-light.png',
    darkWebp: '/screenshots/leap-active-dark.webp',
    darkPng: '/screenshots/leap-active-dark.png',
  }),
  createScreenshotItem({
    id: 'file-preview-pdf',
    tabLabel: 'File Preview (PDF)',
    headline: 'Native PDF split preview with ⌘Y Quick Look',
    altLight:
      'Native macOS GPUI Spark in Light Mode rendering an inline PDF split preview',
    altDark:
      'Native macOS GPUI Spark in Dark Mode rendering an inline PDF split preview',
    lightWebp: '/screenshots/file-preview-pdf-light.webp',
    lightPng: '/screenshots/file-preview-pdf-light.png',
    darkWebp: '/screenshots/file-preview-pdf-dark.webp',
    darkPng: '/screenshots/file-preview-pdf-dark.png',
  }),
  createScreenshotItem({
    id: 'split-preview-drawer',
    tabLabel: 'Split & ⌘K Drawer',
    headline: 'Live Markdown preview and instant ⌘K actions',
    altLight:
      'Native macOS GPUI Spark in Light Mode showing Markdown split preview and Cmd+K drawer',
    altDark:
      'Native macOS GPUI Spark in Dark Mode showing Markdown split preview and Cmd+K drawer',
    lightWebp: '/screenshots/split-preview-drawer-light.webp',
    lightPng: '/screenshots/split-preview-drawer-light.png',
    darkWebp: '/screenshots/split-preview-drawer-dark.webp',
    darkPng: '/screenshots/split-preview-drawer-dark.png',
  }),
  createScreenshotItem({
    id: 'context-switcher',
    tabLabel: 'Context Switcher',
    headline: 'Tab ⇄ cycles Files, Live Grep, and packages',
    altLight:
      'Native macOS GPUI Spark flat Tab context switcher in Light Mode running Live Grep',
    altDark:
      'Native macOS GPUI Spark flat Tab context switcher in Dark Mode running Live Grep',
    lightWebp: '/screenshots/context-switcher-light.webp',
    lightPng: '/screenshots/context-switcher-light.png',
    darkWebp: '/screenshots/context-switcher-dark.webp',
    darkPng: '/screenshots/context-switcher-dark.png',
  }),
];
