export {
  PLATFORM_DOWNLOADS,
  PLATFORM_DOWNLOADS_ZH,
  type PlatformAsset,
  type PlatformDownload,
  SPARK_RELEASE,
  WASM_PLUGIN_BUNDLE,
  WASM_PLUGIN_BUNDLE_ZH,
} from './downloads';
export {
  NATIVE_SCREENSHOTS,
  NATIVE_SHOWCASE_COPY,
  type NativeScreenshotItem,
  type NativeShowcaseCopy,
  type ScreenshotAssetPair,
} from './screenshots';

export interface FlagshipPillar {
  title: string;
  body: string;
}

export const FLAGSHIP_PILLARS: FlagshipPillar[] = [
  {
    title: 'Sub-millisecond local search',
    body: 'Apps, files, and full Mandarin Pinyin rank on every keystroke, with fuzzy query history ready whenever you need it.',
  },
  {
    title: 'Private notes & local AI',
    body: 'Capture checklists in a floating scratchpad synced over encrypted WebDAV, and run local AI models without data leaving your machine.',
  },
  {
    title: '34 MB native footprint',
    body: 'Compiled directly to native GPU code for macOS, Windows, and Linux—no Electron runtime, no background memory bloat.',
  },
];

export interface ContextProviderCard {
  id: 'finder' | 'browser' | 'terminal' | 'editor';
  label: string;
  source: string;
  detected: string;
  boosted: { trigger: string; title: string; badge: string }[];
}

export const CONTEXT_PROVIDERS: ContextProviderCard[] = [
  {
    id: 'finder',
    label: 'Files',
    source: '~/projects/spark/Cargo.toml',
    detected: 'Finder · Explorer · GNOME Files',
    boosted: [
      {
        trigger: 'hash',
        title: 'SHA-256 & BLAKE2 file checksums',
        badge: 'Checksum',
      },
      {
        trigger: 'zip',
        title: 'Compress files with encryption',
        badge: 'Archive',
      },
      {
        trigger: 'gpt',
        title: 'Summarize file with local AI',
        badge: 'Local AI',
      },
    ],
  },
  {
    id: 'browser',
    label: 'Browser',
    source: 'github.com/draki-apps/spark',
    detected: 'Safari · Chromium · Firefox',
    boosted: [
      {
        trigger: 'otp',
        title: 'Auto-fill 2FA for active domain',
        badge: '2FA',
      },
      {
        trigger: 'qr',
        title: 'Share active tab via QR code',
        badge: 'QR Code',
      },
      {
        trigger: 'clip',
        title: 'Save clean link without trackers',
        badge: 'Clean URL',
      },
    ],
  },
  {
    id: 'terminal',
    label: 'Terminal',
    source: 'cwd: ~/projects/spark',
    detected: 'Ghostty · Windows Terminal · Ptyxis · tmux',
    boosted: [
      {
        trigger: 'rg',
        title: 'Live ripgrep in active folder',
        badge: 'Code Search',
      },
      {
        trigger: 'port',
        title: 'Inspect & free listening ports',
        badge: 'Port :3000',
      },
      {
        trigger: 'dk',
        title: 'Start, stop, or shell containers',
        badge: 'Containers',
      },
    ],
  },
  {
    id: 'editor',
    label: 'Editor',
    source: 'Workspace: draki-spark',
    detected: 'VS Code · Zed · Neovim',
    boosted: [
      {
        trigger: 'crate',
        title: 'Check & bump project packages',
        badge: 'Packages',
      },
      {
        trigger: 'note',
        title: 'Filter synced workspace notes',
        badge: 'Notes',
      },
      {
        trigger: 'snip',
        title: 'Expand editor code snippets',
        badge: 'Snippets',
      },
    ],
  },
];

export interface WorkflowDeckCard {
  id: string;
  eyebrow: string;
  title: string;
  accent: string;
  rows: { trigger: string; title: string; meta: string }[];
}

export const WORKFLOW_DECK: WorkflowDeckCard[] = [
  {
    id: 'notes-ai',
    eyebrow: 'Notes, AI & Math',
    title: 'Floating notes, local AI & unit math',
    accent: '#2b8cff',
    rows: [
      {
        trigger: 'note',
        title: 'Markdown notes & WebDAV',
        meta: 'Synced',
      },
      {
        trigger: 'gpt',
        title: 'Local Ollama & AI prompts',
        meta: 'Private',
      },
      {
        trigger: 'cb',
        title: 'Clipboard history & OCR',
        meta: 'Local',
      },
      {
        trigger: '=',
        title: 'Math, currency & unit calc',
        meta: 'Instant',
      },
    ],
  },
  {
    id: 'dev',
    eyebrow: 'Design & Security',
    title: 'Color contrast, checksums, JWT & 2FA',
    accent: '#10b981',
    rows: [
      {
        trigger: 'color',
        title: 'WCAG & OKLCH color picker',
        meta: 'AAA 14.6',
      },
      {
        trigger: 'hash',
        title: 'SHA-256 & BLAKE2b checksums',
        meta: 'Verify',
      },
      {
        trigger: 'otp',
        title: 'Keychain-backed 2FA codes',
        meta: 'Keychain',
      },
      {
        trigger: 'jwt',
        title: 'Offline JWT & TLS inspector',
        meta: 'Offline',
      },
    ],
  },
  {
    id: 'ops',
    eyebrow: 'Files & Cloud Ops',
    title: 'File preview, live browser tabs & containers',
    accent: '#f59e0b',
    rows: [
      {
        trigger: '~/',
        title: 'File preview & folder tools',
        meta: 'Preview',
      },
      {
        trigger: 'tab',
        title: 'Search live browser tabs',
        meta: '7 apps',
      },
      {
        trigger: 'dk',
        title: 'Containers, K8s & ports',
        meta: 'DevOps',
      },
      {
        trigger: 'ssh',
        title: 'One-key SSH host launcher',
        meta: 'SSH',
      },
    ],
  },
];

export const FAQ_ITEMS = [
  {
    question: 'Does Spark run Electron or an embedded browser?',
    answer:
      'No. Spark is built in pure Rust and renders directly on your GPU—no Chromium, Node.js, or background web views.',
  },
  {
    question: 'How fast is local search on large drives?',
    answer:
      'Results rank in under a millisecond across apps, local files, and full Mandarin Pinyin while keeping idle memory around 34 MB.',
  },
  {
    question: 'Where are my notes and AI API keys stored?',
    answer:
      'Keys and credentials stay strictly inside macOS Keychain, Windows Credential Manager, or GNOME Keyring. Notes sync over HTTPS WebDAV with automatic conflict copies.',
  },
  {
    question: "Can I turn off built-in extensions I don't need?",
    answer:
      'Yes. Every one of the 38 built-in extensions runs in an isolated permission sandbox and uses zero memory or CPU when turned off.',
  },
];
