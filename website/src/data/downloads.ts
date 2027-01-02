const SPARK_REPO_URL = 'https://github.com/draki-apps/spark';
const SPARK_VERSION = '0.3.2'; // x-release-please-version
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
      'Native Metal GPU rendering, Quick Look spacebar previews, Touch ID Keychain protection, offline screen OCR, and compact incremental updates.',
    installHint:
      'Drag Spark.app to Applications, then launch to choose Cmd+Space or Alt+Space.',
    manifest: 'update-manifest-macos-aarch64.json',
    assets: [
      {
        label: 'Disk Image (.dmg)',
        filename: 'spark-macos-aarch64.dmg',
        size: '28.6 MB',
        primary: true,
        notes: 'Signed Spark.app installer',
      },
      {
        label: 'App Archive (.app.tar.gz)',
        filename: 'spark-macos-aarch64.app.tar.gz',
        size: '27.2 MB',
        notes: 'Signed app · delta updates',
      },
      {
        label: 'Standalone Binary (.tar.gz)',
        filename: 'spark-macos-aarch64.tar.gz',
        size: '26.8 MB',
        notes: 'CLI & desktop executable',
      },
    ],
  },
  {
    id: 'linux',
    name: 'Linux',
    arch: 'x86_64 · Wayland & X11',
    summary:
      'Native Vulkan GPU rendering, GNOME Keyring integration, desktop color picker & offline OCR, Flatpak/Snap discovery, and live browser tab search.',
    installHint:
      'sudo apt install ./spark-linux-x86_64.deb (or sudo dnf install ./spark-linux-x86_64.rpm)',
    manifest: 'update-manifest-linux-x86_64.json',
    assets: [
      {
        label: 'Debian / Ubuntu (.deb)',
        filename: 'spark-linux-x86_64.deb',
        size: '45.7 MB',
        primary: true,
        notes: 'Ubuntu 24.04+, Debian, Mint',
      },
      {
        label: 'Fedora / RHEL (.rpm)',
        filename: 'spark-linux-x86_64.rpm',
        size: '38.9 MB',
        notes: 'Fedora, RHEL, Rocky, SUSE',
      },
      {
        label: 'Portable AppImage (.AppImage)',
        filename: 'spark-linux-x86_64.AppImage',
        size: '45.6 MB',
        notes: 'Single-file · delta updates',
      },
      {
        label: 'Standalone Binary (.tar.gz)',
        filename: 'spark-linux-x86_64.tar.gz',
        size: '38.9 MB',
        notes: 'Portable executable archive',
      },
    ],
  },
  {
    id: 'windows',
    name: 'Windows',
    arch: 'x86_64 · Windows 10 / 11',
    summary:
      'Native DirectX & Vulkan GPU rendering, Windows Credential Manager vault, instant file thumbnails, Start Menu indexing, and window tiling.',
    installHint:
      'Run spark-windows-x86_64-setup.exe or extract spark-windows-x86_64.zip anywhere.',
    manifest: 'update-manifest-windows-x86_64.json',
    assets: [
      {
        label: 'Windows Installer (-setup.exe)',
        filename: 'spark-windows-x86_64-setup.exe',
        size: '26.1 MB',
        primary: true,
        notes: 'Installer + Start Menu',
      },
      {
        label: 'Portable Archive (.zip)',
        filename: 'spark-windows-x86_64.zip',
        size: '27.2 MB',
        notes: 'Zero-install portable zip',
      },
    ],
  },
];

export const PLATFORM_DOWNLOADS_ZH: PlatformDownload[] = [
  {
    id: 'macos',
    name: 'macOS',
    arch: 'Apple Silicon (aarch64)',
    summary:
      '原生 Metal GPU 硬件渲染、空格快速预览、Touch ID 系统钥匙串保护、离线屏幕文字识别与后台无感增量更新。',
    installHint:
      '将 Spark.app 拖入“应用程序”文件夹，首次启动即可选择 Cmd+Space 或 Alt+Space 呼出。',
    manifest: 'update-manifest-macos-aarch64.json',
    assets: [
      {
        label: '磁盘映像安装包 (.dmg)',
        filename: 'spark-macos-aarch64.dmg',
        size: '28.6 MB',
        primary: true,
        notes: '已签名图形安装包',
      },
      {
        label: '应用归档包 (.app.tar.gz)',
        filename: 'spark-macos-aarch64.app.tar.gz',
        size: '27.2 MB',
        notes: '签名归档 · 支持增量更新',
      },
      {
        label: '独立可执行文件 (.tar.gz)',
        filename: 'spark-macos-aarch64.tar.gz',
        size: '26.8 MB',
        notes: '免安装独立可执行程序',
      },
    ],
  },
  {
    id: 'linux',
    name: 'Linux',
    arch: 'x86_64 · Wayland & X11',
    summary:
      '原生 Vulkan GPU 硬件渲染、系统密钥环集成、屏幕取色与离线文字识别、Flatpak/Snap 应用索引与浏览器活动标签页直达。',
    installHint:
      '执行 sudo apt install ./spark-linux-x86_64.deb（或 sudo dnf install ./spark-linux-x86_64.rpm）安装。',
    manifest: 'update-manifest-linux-x86_64.json',
    assets: [
      {
        label: 'Debian / Ubuntu 安装包 (.deb)',
        filename: 'spark-linux-x86_64.deb',
        size: '45.7 MB',
        primary: true,
        notes: 'Ubuntu 24.04+ · Debian',
      },
      {
        label: 'Fedora / RHEL 安装包 (.rpm)',
        filename: 'spark-linux-x86_64.rpm',
        size: '38.9 MB',
        notes: 'Fedora · RHEL · openSUSE',
      },
      {
        label: '便携单文件版 (.AppImage)',
        filename: 'spark-linux-x86_64.AppImage',
        size: '45.6 MB',
        notes: '单文件便携版 · 增量更新',
      },
      {
        label: '独立可执行文件 (.tar.gz)',
        filename: 'spark-linux-x86_64.tar.gz',
        size: '38.9 MB',
        notes: '免安装二进制压缩包',
      },
    ],
  },
  {
    id: 'windows',
    name: 'Windows',
    arch: 'x86_64 · Windows 10 / 11',
    summary:
      '原生 DirectX / Vulkan 硬件渲染、系统凭据管理器加密保护、高清文件缩略图预览、开始菜单秒级索引与桌面窗口分屏。',
    installHint:
      '直接运行 spark-windows-x86_64-setup.exe 安装，或将 .zip 便携包解压至任意目录即开即用。',
    manifest: 'update-manifest-windows-x86_64.json',
    assets: [
      {
        label: 'Windows 安装程序 (-setup.exe)',
        filename: 'spark-windows-x86_64-setup.exe',
        size: '26.1 MB',
        primary: true,
        notes: '安装程序 · 自动配置菜单',
      },
      {
        label: '免安装便携包 (.zip)',
        filename: 'spark-windows-x86_64.zip',
        size: '27.2 MB',
        notes: '解压即用免安装便携包',
      },
    ],
  },
];

export const WASM_PLUGIN_BUNDLE = {
  filename: `spark-wasm-plugins-${SPARK_TAG}.tar.gz`,
  count: 38,
  highlights: [
    'Window tiling & system switches',
    'Live browser tabs, 2FA codes, QR & offline OCR',
    'Full-text code search, archives, checksums & color contrast',
    'Containers, Kubernetes, SSH hosts & local port manager',
    'Floating notes, local AI prompts, snippets & unit math',
  ],
};

export const WASM_PLUGIN_BUNDLE_ZH = {
  filename: `spark-wasm-plugins-${SPARK_TAG}.tar.gz`,
  count: 38,
  highlights: [
    '窗口分屏布局与系统快捷开关',
    '浏览器活动标签页、双因素验证码、二维码与离线识字',
    '代码全文检索、压缩归档、文件校验与色彩对比度检测',
    '容器管理、Kubernetes 切换、SSH 远程连接与本地端口清理',
    '悬浮快速笔记、本地 AI 问答、代码片段展开与科学换算',
  ],
};
