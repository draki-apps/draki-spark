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
    eyebrow: '3-OS NATIVE GPUI PARITY',
    title: 'macOS, Windows 10/11 & Linux GNOME (Wayland / X11)',
    body: 'Compiled ahead of time from Draki TSX into native GPUI 0.3 (Metal, DirectX, Vulkan). 64×64 OS icon caches, native paste restoration, ~34 MB idle RSS, and zero Electron/JS runtime.',
    chips: ['Metal · DX · Vulkan', 'Wayland & X11', '~34 MB RSS'],
  },
  {
    eyebrow: '0MS SEARCH & SQLITE FRECENCY',
    title: 'Instant local index, Mandarin Pinyin & 2-launch latches',
    body: 'In-memory WAL frecency.sqlite with 14-day exponential decay and 2-consecutive-launch keyword latches across apps, 20,992-char Pinyin, Numbat (= 128 * 4), WCAG contrast, bookmarks, and files.',
    chips: ['frecency.sqlite', 'pinyin.bin', '= 128 * 4'],
  },
  {
    eyebrow: 'QUICK NOTES & WEBDAV SYNC',
    title: 'Conflict-safe Markdown scratchpad synced via OS Keychain',
    body: 'Capture memos and filter by #tag (note #work, note ship v0.4) with live split Markdown preview. Cross-device WebDAV sync enforces HTTPS and stores credentials exclusively in OS Keychain / Secret Service.',
    chips: ['note #work', 'HTTPS WebDAV', 'OS Keychain'],
  },
  {
    eyebrow: 'QUICK AI (BYOK + LOCAL OLLAMA)',
    title: 'Air-gapped local Ollama or Keychain-backed BYOK models',
    body: 'Run gpt summarize, gpt fix, or @model prompts against your local Ollama daemon (127.0.0.1:11434) with zero cloud egress, or use Keychain-stored Anthropic, OpenAI, and Gemini keys.',
    chips: ['gpt summarize', 'gpt fix', '@ollama local'],
  },
  {
    eyebrow: 'CLIPBOARD OCR & 37 WASM PLUGINS',
    title: 'Password-manager exclusion + default-deny Wasmtime sandbox',
    body: 'SQLite clipboard history automatically excludes 1Password/Bitwarden/Keychain conceals while indexing screenshot text via Apple Vision, WinRT, and Tesseract. Pair with 37 toggleable wasm32-wasip2 plugins.',
    chips: ['Secret Excluded', 'Vision · WinRT OCR', '37 WASM Plugins'],
  },
  {
    eyebrow: 'STACKED SWITCHER & EXTERNAL I18N',
    title: 'Layered Tab ⇄ context deck & locales/*.json catalogs',
    body: 'An explicit stacked card pill switcher cycles sibling tools in context (Files ⇄ Live Grep ⇄ Crates ⇄ Notes) via Tab, paired with external locales/en.json & locales/zh-CN.json catalogs and 45 offline MDX guides.',
    chips: ['Tab ⇄ Deck', 'locales/*.json', '45 MDX Guides'],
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
    detected: 'Finder · Shell.Application · FileManager1 · Tab ⇄ Deck',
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
    detected: 'Cargo.toml & package.json + Stacked Tab ⇄ Ring',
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
    title: 'Stacked Tab ⇄ deck, live tabs & containers',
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
    question: 'How does 0ms search ranking and SQLite frecency work?',
    answer:
      'Spark caches frecency.sqlite (WAL mode) in memory so fuzzy + 20,992-character Mandarin Pinyin queries execute in 0ms with zero blocking I/O, combining 14-day exponential decay with 2-consecutive-launch keyword latches.',
  },
  {
    question:
      'How do Quick Notes, WebDAV sync, and Quick AI protect private data?',
    answer:
      'WebDAV passwords and BYOK AI keys live exclusively in macOS Keychain, Windows Credential Manager (advapi32), or GNOME Keyring (secret-tool) over enforced HTTPS. Quick Notes syncs conflict-safe Markdown, Clipboard History excludes password-manager conceals, and Quick AI supports 100% offline local Ollama.',
  },
  {
    question: 'Are all 37 WASM plugins sandboxed and individually toggleable?',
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
    desc: 'Stacked Context Switcher (Tab ⇄ Files · Live Grep · Crates)',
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
