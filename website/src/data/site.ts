const SPARK_REPO_URL = 'https://github.com/draki-apps/spark';
const SPARK_VERSION = '0.3.1';
const SPARK_TAG = `v${SPARK_VERSION}`;

export const SPARK_RELEASE = {
  version: SPARK_VERSION,
  tag: SPARK_TAG,
  releaseUrl: `${SPARK_REPO_URL}/releases/tag/${SPARK_TAG}`,
  downloadBase: `${SPARK_REPO_URL}/releases/download/${SPARK_TAG}`,
  repoUrl: SPARK_REPO_URL,
  drakiUrl: 'https://draki-apps.github.io/draki/',
};

export interface PlatformAsset {
  label: string;
  filename: string;
  size: string;
  primary?: boolean;
  notes: string;
}

export interface PlatformDownload {
  id: 'macos' | 'linux' | 'windows';
  name: string;
  arch: string;
  summary: string;
  installHint: string;
  manifest: string;
  assets: PlatformAsset[];
}

export const PLATFORM_DOWNLOADS: PlatformDownload[] = [
  {
    id: 'macos',
    name: 'macOS',
    arch: 'Apple Silicon (aarch64)',
    summary:
      'Native GPUI Metal renderer, Quick Look previews, Touch ID Keychain vault, Vision OCR, Launch at Login, and atomic .app.tar.gz differential updates.',
    installHint:
      'Drag Spark.app to Applications, then launch to choose Cmd+Space or Alt+Space.',
    manifest: 'update-manifest-macos-aarch64.json',
    assets: [
      {
        label: 'Disk Image (.dmg)',
        filename: 'spark-macos-aarch64.dmg',
        size: '28.6 MB',
        primary: true,
        notes: 'Recommended installer with signed Spark.app bundle',
      },
      {
        label: 'App Archive (.app.tar.gz)',
        filename: 'spark-macos-aarch64.app.tar.gz',
        size: '27.2 MB',
        notes: 'Signed rsyncable bundle with updater-plus .blockmap',
      },
      {
        label: 'Raw Binary (.tar.gz)',
        filename: 'spark-macos-aarch64.tar.gz',
        size: '26.8 MB',
        notes: 'Standalone CLI / desktop binary',
      },
    ],
  },
  {
    id: 'linux',
    name: 'Linux',
    arch: 'x86_64 (GNOME Wayland & X11)',
    summary:
      'Native GPUI Vulkan renderer, GNOME Keyring (secret-tool), xdg-desktop-portal eyedropper & OCR, Nautilus & /proc context, Flatpak/Snap discovery, and CDP/mozLz40 live tabs.',
    installHint:
      'sudo apt install ./spark-linux-x86_64.deb  (or sudo dnf install ./spark-linux-x86_64.rpm)',
    manifest: 'update-manifest-linux-x86_64.json',
    assets: [
      {
        label: 'Debian / Ubuntu (.deb)',
        filename: 'spark-linux-x86_64.deb',
        size: '45.7 MB',
        primary: true,
        notes: 'Ubuntu 24.04+, Debian, Pop!_OS',
      },
      {
        label: 'Fedora / RHEL (.rpm)',
        filename: 'spark-linux-x86_64.rpm',
        size: '38.9 MB',
        notes: 'Fedora, Rocky, openSUSE',
      },
      {
        label: 'Portable AppImage (.AppImage)',
        filename: 'spark-linux-x86_64.AppImage',
        size: '45.6 MB',
        notes: 'Self-contained single-file bundle with .blockmap',
      },
      {
        label: 'Raw Binary (.tar.gz)',
        filename: 'spark-linux-x86_64.tar.gz',
        size: '38.9 MB',
        notes: 'Standalone executable',
      },
    ],
  },
  {
    id: 'windows',
    name: 'Windows',
    arch: 'x86_64 (Windows 10 / 11)',
    summary:
      'Native GPUI DirectX/Vulkan renderer, Win32 Credential Manager, IShellItemImageFactory thumbnails & 64×64 icons, Start Menu/Appx indexing, Explorer & PEB context, and DWM window tiling.',
    installHint:
      'Run spark-windows-x86_64-setup.exe or unzip spark-windows-x86_64.zip anywhere.',
    manifest: 'update-manifest-windows-x86_64.json',
    assets: [
      {
        label: 'Windows Installer (-setup.exe)',
        filename: 'spark-windows-x86_64-setup.exe',
        size: '26.1 MB',
        primary: true,
        notes: 'NSIS installer with Start Menu entry & differential updates',
      },
      {
        label: 'Portable Bundle (.zip)',
        filename: 'spark-windows-x86_64.zip',
        size: '27.2 MB',
        notes: 'Extract and run with zero installation',
      },
    ],
  },
];

export const WASM_PLUGIN_BUNDLE = {
  filename: `spark-wasm-plugins-${SPARK_TAG}.tar.gz`,
  count: 37,
  highlights: [
    'System & Window (sys, wm, win, menu)',
    'Browser & Vault (tab, bm, hist, clip, otp, bw, qr, ocr)',
    'Files & Crypto (rg, proj, zip, img, pdf, hash, jwt, color)',
    'Dev & Cloud Ops (dk, k8s, ssh, port, top, ts, tmux, crate, npm)',
    'AI & Text (gpt/claude/gemini, gh, dev, snip, ql, em, tr, case)',
  ],
};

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
    detected: 'Finder · Shell.Application · FileManager1',
    headline: 'Act on selected files immediately',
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
        trigger: 'pdf',
        title: 'Merge PDFs, OCR text, or export page PNGs',
        badge: 'PDFKit',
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
        title: 'Strip utm_*/fbclid & clip Markdown',
        badge: 'Clean URL',
      },
    ],
  },
  {
    id: 'terminal',
    label: 'Terminal',
    source: 'cwd: ~/projects/spark (Ghostty / wt / Ptyxis)',
    detected: 'proc_pidinfo · Win32 PEB · /proc/<pid>/cwd',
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
    detected: 'Cargo.toml & package.json aware',
    headline: 'Update dependencies & insert VS Code snippets',
    boosted: [
      {
        trigger: 'crate',
        title: '1-click Cargo.toml dependency updater',
        badge: 'crates.io',
      },
      {
        trigger: 'npm',
        title: 'Check outdated package.json versions',
        badge: 'npm',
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
    id: 'files',
    eyebrow: 'FILES & RICH PREVIEW',
    title: 'Split preview, Quick Look & scan studio',
    accent: '#2b8cff',
    rows: [
      {
        trigger: '~/',
        title: 'Clickable breadcrumbs & syntax preview',
        meta: 'Cmd+Y QL',
      },
      {
        trigger: 'zip',
        title: 'ZIP-bomb & Zip-Slip safe archive tools',
        meta: 'Encrypt',
      },
      {
        trigger: 'img',
        title: 'Document flatten, red-seal clean & PDF',
        meta: 'Batch',
      },
      {
        trigger: 'ocr',
        title: 'Offline Vision / WinRT / Tesseract & QR',
        meta: 'Local',
      },
    ],
  },
  {
    id: 'dev',
    eyebrow: 'DEVELOPER & SECURITY',
    title: 'Offline crypto, JWT, 2FA & packages',
    accent: '#34d399',
    rows: [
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
      {
        trigger: 'color',
        title: 'Screen eyedropper + HEX/RGB/HSL/OKLCH',
        meta: 'Swatch',
      },
    ],
  },
  {
    id: 'ops',
    eyebrow: 'BROWSER & CLOUD OPS',
    title: 'Tabs, Docker, Kubernetes & SSH in milliseconds',
    accent: '#f59e0b',
    rows: [
      {
        trigger: 'tab',
        title: 'Live tabs via AppleScript, CDP & Firefox mozLz40',
        meta: '7 Browsers',
      },
      {
        trigger: 'dk',
        title: 'Containers, images & one-key shell exec',
        meta: 'Docker',
      },
      {
        trigger: 'k8s',
        title: 'Switch kubeconfig contexts & port-forward',
        meta: 'kubectl',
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
      'No. Draki compiles TSX views ahead of time into native Rust GPUI code. Desktop Spark ships as a pure Rust binary with zero Chromium or Node runtime.',
  },
  {
    question:
      'How does the browser live preview work without a backend server?',
    answer:
      'The preview compiles the real Draki GPUI 0.3 frontend together with nucleo-matcher, Numbat, Crown hashes, qrcode, and the embedded pinyin table directly to wasm32-unknown-unknown on WebGPU/WebGL2.',
  },
  {
    question: 'Are plugins isolated and can unused features be disabled?',
    answer:
      'All 37 bundled WebAssembly (wasm32-wasip2) plugins and core modules can be toggled independently in Settings. Disabled plugins perform zero work, and WASM plugins run under Wasmtime memory/epoch caps, scoped paths, and DNS SSRF allowlists.',
  },
  {
    question:
      'How are secrets, Launch at Login, and updates handled across OSes?',
    answer:
      'Vault keys use macOS Keychain, Windows Credential Manager (advapi32), or GNOME Keyring (secret-tool). Settings → General provides silent --hidden Launch at Login (draki-plugin-autostart) and cached-baseline updater-plus differential updates.',
  },
];

export const PREVIEW_CHEAT_SHEET = [
  {
    cmd: '100 km to miles',
    desc: 'Numbat scientific & unit calculator (WASM)',
  },
  { cmd: '#2b8cff', desc: 'Live color swatch + HEX / RGB / HSL / OKLCH' },
  { cmd: 'hash spark', desc: 'Crown SHA-256, MD5, SM3, BLAKE2b & Base64' },
  {
    cmd: '~/projects/spark/',
    desc: 'Virtual file browser, breadcrumbs & ZIP preview',
  },
  { cmd: 'sys ', desc: 'Live inline OS switches (Dark Mode updates canvas)' },
  { cmd: 'tab ', desc: 'Live browser tab search & Clean URL / QR sync' },
  { cmd: 'otp ', desc: 'Browser-matched TOTP vault codes' },
  { cmd: 'jwt ', desc: 'Offline JWT header & payload decoder' },
  { cmd: 'wx', desc: 'Chinese pinyin matching via embedded pinyin.bin' },
  { cmd: 'Esc', desc: 'Enter Vim NORMAL mode (1-9 leap, A-G footer chips)' },
];
