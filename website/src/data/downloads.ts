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
        label: 'App Archive (.app.tar.zst / .tar.gz)',
        filename: 'spark-macos-aarch64.app.tar.gz',
        size: '27.2 MB',
        notes: 'Signed bundle with updater-plus 0.8.1 FastCDC .blockmap',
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
  count: 38,
  highlights: [
    'System & Window (sys, wm, win, menu)',
    'Browser & Vault (tab, bm, hist, clip, otp, bw, qr, ocr)',
    'Files & Crypto (rg, proj, zip, img, pdf, hash, jwt, color)',
    'Dev & Cloud Ops (dk, k8s, ssh, port, top, ts, tmux, crate, npm)',
    'Quick AI, Notes & Text (gpt/@ollama streaming, note, gh, dev, snip, ql, em, tr, case)',
  ],
};
