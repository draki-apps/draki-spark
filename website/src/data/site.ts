export {
  PLATFORM_DOWNLOADS,
  type PlatformAsset,
  type PlatformDownload,
  SPARK_RELEASE,
  WASM_PLUGIN_BUNDLE,
} from './downloads';
export {
  NATIVE_SCREENSHOTS,
  NATIVE_SHOWCASE_COPY,
  type NativeScreenshotItem,
  type NativeShowcaseCopy,
  type ScreenshotAssetPair,
} from './screenshots';

export interface FlagshipPillar {
  eyebrow: string;
  title: string;
  body: string;
  chips: string[];
}

export const FLAGSHIP_PILLARS: FlagshipPillar[] = [
  {
    eyebrow: '0MS TIER-1 LOCAL SEARCH',
    title: 'p50 = 151 µs · p99 < 200 µs · 0 B retained heap',
    body: 'CountingAllocator-verified local search paired with pure-Rust zero-fork macOS app scanning, a 4 MiB LRU file cache, WAL frecency.sqlite (14-day decay + 2-launch latches), and 20,992-char Mandarin Pinyin.',
    chips: ['151 µs p50', '0 B Heap', '4 MiB LRU'],
  },
  {
    eyebrow: 'ZSH-STYLE QUERY HISTORY & GHOST',
    title: 'Fuzzy Ctrl+R drawer & inline ghost completion',
    body: 'Press Ctrl+R for the fuzzy query history drawer, cycle prefix matches with Alt+↑/↓, and accept inline ghost suggestions with Ctrl+E or Alt+→. Secrets and sensitive commands are excluded automatically.',
    chips: ['Ctrl+R Drawer', 'Alt+↑/↓ Cycle', 'Ctrl+E Ghost'],
  },
  {
    eyebrow: 'FLOATING QUICK NOTES (/NOTES)',
    title: 'Translucent GPUI window + ETag WebDAV auto-sync',
    body: 'Dedicated translucent Quick Notes window with clickable Markdown checklists, #tag filters, and Daily Note (CmdOrCtrl+D). HTTPS Keychain WebDAV sync enforces If-Match/412 non-destructive .conflict-*.md copies.',
    chips: ['/notes Window', 'CmdOrCtrl+D', 'If-Match / 412'],
  },
  {
    eyebrow: 'QUICK AI (BYOK + LOCAL OLLAMA)',
    title: 'Air-gapped Ollama streaming or Keychain BYOK',
    body: 'Run gpt summarize, gpt fix, or @model prompts against local Ollama (127.0.0.1:11434) with live streaming and zero cloud egress, or use Keychain-stored Anthropic, OpenAI, and Gemini keys.',
    chips: ['gpt summarize', 'Ollama Stream', 'OS Keychain'],
  },
  {
    eyebrow: 'UPDATER-PLUS 0.8.1 DIFFERENTIAL',
    title: 'FastCDC --changing-last & atomic rollback',
    body: 'Ships FastCDC differential updates with --changing-last packing, .app.tar.zst support, and symlink-hardened atomic rollback verified by SHA-256 and Ed25519 signatures across all three desktop OSes.',
    chips: ['updater-plus 0.8.1', '.app.tar.zst', 'Atomic Rollback'],
  },
  {
    eyebrow: '3-OS PARITY & 38 WASM PLUGINS',
    title: 'Native GPUI 0.3 + default-deny Wasmtime sandbox',
    body: 'Compiled ahead of time for macOS, Windows 10/11, and Linux GNOME (Wayland/X11) at ~34 MB idle RSS with zero Electron. Pair with 38 toggleable wasm32-wasip2 plugins and 45 offline MDX guides.',
    chips: ['~34 MB RSS', '38 WASM Plugins', 'Flat Tab ⇄ Strip'],
  },
];

export interface ContextProviderCard {
  id: 'finder' | 'browser' | 'terminal' | 'editor';
  label: string;
  source: string;
  detected: string;
  headline: string;
  boosted: { trigger: string; title: string; badge: string }[];
}

export const CONTEXT_PROVIDERS: ContextProviderCard[] = [
  {
    id: 'finder',
    label: 'Finder, Explorer & Files',
    source: 'Selected: ~/projects/spark/Cargo.toml',
    detected: 'Finder · Shell.Application · FileManager1 · Flat Tab ⇄ Strip',
    headline: 'Act on selected files & cycle sibling tools',
    boosted: [
      {
        trigger: 'hash',
        title: 'SHA-256 / MD5 / SM3 (auto-stream < 16 MiB)',
        badge: 'Crown',
      },
      {
        trigger: 'zip',
        title: 'Compress selected files (optional -p password)',
        badge: 'ZIP-Safe',
      },
      {
        trigger: 'gpt',
        title: 'Summarize or audit selected file via BYOK / Ollama',
        badge: 'Quick AI',
      },
    ],
  },
  {
    id: 'browser',
    label: 'Live Browser',
    source: 'Active Tab: github.com/draki-apps/spark',
    detected: 'AppleScript · Chromium CDP · Firefox mozLz40',
    headline: 'Auto-match credentials, tabs & QR codes',
    boosted: [
      {
        trigger: 'otp',
        title: 'GitHub · 482 917 (auto-matched to host)',
        badge: 'Current Site',
      },
      {
        trigger: 'qr',
        title: 'Instant QR matrix of active tab URL',
        badge: 'Auto Sync',
      },
      {
        trigger: 'clip',
        title: 'Strip utm_*/fbclid & clip into Quick Notes',
        badge: 'Clean URL',
      },
    ],
  },
  {
    id: 'terminal',
    label: 'Terminal',
    source: 'cwd: ~/projects/spark (Ghostty / wt / Ptyxis)',
    detected: 'proc_pidinfo · Win32 PEB · /proc/<pid>/cwd + tmux',
    headline: 'Pin Live Grep & DevOps to your working directory',
    boosted: [
      {
        trigger: 'rg',
        title: 'Ripgrep pinned directly to active cwd',
        badge: 'Live Grep',
      },
      {
        trigger: 'port',
        title: 'Inspect listening TCP ports & SIGTERM',
        badge: ':3000',
      },
      {
        trigger: 'dk',
        title: 'Start, stop, or shell into containers',
        badge: 'Docker',
      },
    ],
  },
  {
    id: 'editor',
    label: 'Code Editors',
    source: 'Workspace: draki-spark (VS Code)',
    detected: 'Cargo.toml & package.json + Flat Tab ⇄ Pill Strip',
    headline: 'Update dependencies, capture #work notes & snippets',
    boosted: [
      {
        trigger: 'crate',
        title: '1-click Cargo.toml dependency updater',
        badge: 'crates.io',
      },
      {
        trigger: 'note',
        title: 'Filter #work scratchpad notes synced via WebDAV',
        badge: 'Markdown',
      },
      {
        trigger: 'snip',
        title: 'Imported VS Code / Neovim JSONC snippets',
        badge: 'Fill...',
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
    eyebrow: 'NOTES, AI & CLIPBOARD',
    title: 'Markdown scratchpad, local Ollama & OCR',
    accent: '#2b8cff',
    rows: [
      {
        trigger: 'note',
        title: 'Quick Notes #tag filter & HTTPS WebDAV sync',
        meta: 'Keychain',
      },
      {
        trigger: 'gpt',
        title: 'Summarize, fix & @ollama local inference',
        meta: 'BYOK/Local',
      },
      {
        trigger: 'cb',
        title: 'Password-excluded clipboard + image OCR',
        meta: 'SQLite WAL',
      },
      {
        trigger: '=',
        title: 'Numbat math & units (= 128 * 4, 100 km to mi)',
        meta: '0ms Calc',
      },
    ],
  },
  {
    id: 'dev',
    eyebrow: 'DEVELOPER & ACCESSIBILITY',
    title: 'WCAG contrast, crypto, JWT & 2FA vault',
    accent: '#10b981',
    rows: [
      {
        trigger: 'color',
        title: 'WCAG 2.1 contrast (#1e293b vs #ffffff) & OKLCH',
        meta: 'AAA 14.6:1',
      },
      {
        trigger: 'hash',
        title: 'Streaming SHA-256, MD5, BLAKE2b & SM3',
        meta: 'Crown',
      },
      {
        trigger: 'otp',
        title: 'Keychain / Credential Mgr / GNOME Keyring 2FA',
        meta: 'WebDAV',
      },
      {
        trigger: 'jwt',
        title: 'Offline JWT claims & X.509 cert inspector',
        meta: 'Local',
      },
    ],
  },
  {
    id: 'ops',
    eyebrow: 'FILES, BROWSER & CLOUD OPS',
    title: 'Flat Tab ⇄ pill strip, live tabs & containers',
    accent: '#f59e0b',
    rows: [
      {
        trigger: '~/',
        title: 'Split preview + Tab ⇄ (Files / rg / crate)',
        meta: 'Cmd+Y QL',
      },
      {
        trigger: 'tab',
        title: 'Live tabs via AppleScript, CDP & Firefox mozLz40',
        meta: '7 Browsers',
      },
      {
        trigger: 'dk',
        title: 'Containers, K8s contexts & port killer',
        meta: 'DevOps',
      },
      {
        trigger: 'ssh',
        title: 'Recursive ~/.ssh/config & ProxyJump connect',
        meta: 'Terminal',
      },
    ],
  },
];

export const FAQ_ITEMS = [
  {
    question: 'Does Spark run Electron or a JavaScript runtime on desktop?',
    answer:
      'No. Draki compiles TSX views ahead of time into native Rust GPUI 0.3 code, loading external locales/en.json and locales/zh-CN.json catalogs at startup with zero Chromium or Node runtime.',
  },
  {
    question: 'How fast is Tier-1 local search and query history?',
    answer:
      'CountingAllocator benchmarks confirm p50 = 151 µs, p99 < 200 µs, and 0 B net retained heap across WAL frecency.sqlite, 20,992-character Mandarin Pinyin, pure-Rust zero-fork macOS app scanning, and a 4 MiB LRU file cache. Zsh-style history adds Ctrl+R fuzzy drawer, Alt+↑/↓ prefix cycling, and Ctrl+E / Alt+→ ghost completion with automatic secret exclusion.',
  },
  {
    question:
      'How do floating Quick Notes (/notes), WebDAV sync, and Quick AI protect private data?',
    answer:
      'WebDAV passwords and BYOK AI keys live exclusively in macOS Keychain, Windows Credential Manager (advapi32), or GNOME Keyring (secret-tool) over enforced HTTPS. The floating /notes window syncs via ETag If-Match/412 with non-destructive .conflict-*.md copies, Clipboard History excludes password-manager conceals, and Quick AI supports 100% offline Ollama streaming.',
  },
  {
    question: 'Are all 38 WASM plugins sandboxed and individually toggleable?',
    answer:
      'Yes. Every wasm32-wasip2 plugin runs inside Wasmtime with memory caps, epoch interruption budgets, scoped paths, and default-deny DNS SSRF allowlists—and performs zero work when toggled off.',
  },
];

export const PREVIEW_CHEAT_SHEET = [
  {
    cmd: 'note #work',
    desc: 'Filter Quick Notes scratchpad by #tag with WebDAV preview',
  },
  {
    cmd: 'note ship v0.4',
    desc: 'Capture a new conflict-safe Markdown note live in WASM',
  },
  {
    cmd: 'gpt summarize',
    desc: 'Quick AI context summary (BYOK Keychain + Local Ollama)',
  },
  {
    cmd: 'gpt fix',
    desc: 'Quick AI diagnostic patch & clipboard rewrite preview',
  },
  {
    cmd: '= 128 * 4',
    desc: 'Numbat math & dimensional unit calculator (= 512)',
  },
  {
    cmd: '#1e293b vs #ffffff',
    desc: 'WCAG 2.1 AA/AAA color contrast audit (14.63:1 Pass)',
  },
  {
    cmd: '~/projects/spark/',
    desc: 'Flat single-row Tab ⇄ Context Switcher (Files · Live Grep · Crates)',
  },
  {
    cmd: 'wx / bj',
    desc: '0ms Mandarin Pinyin app search + 2-launch frecency latch',
  },
  {
    cmd: 'sys ',
    desc: 'Live inline OS switches (Dark Mode updates GPUI canvas)',
  },
  {
    cmd: 'Esc',
    desc: 'Enter Vim NORMAL mode (1-9 row leap, A-G footer slots)',
  },
];
