export type HelpCategory = 'feature' | 'core' | 'wasm';

export interface HelpDocMeta {
  id: string;
  title: string;
  titleZh: string;
  trigger: string;
  category: HelpCategory;
  summary: string;
  summaryZh: string;
}

export const HELP_DOCS_META: readonly HelpDocMeta[] = [
  {
    id: 'marks',
    title: 'Global Single-Letter Marks',
    titleZh: '全局单字母标记',
    trigger: "mk / '",
    category: 'feature',
    summary:
      'Pin up to 26 folders, files, apps, and URLs for two-keystroke jumps',
    summaryZh: '最多固定 26 个文件夹、文件、应用或网址，两次按键瞬时跳转',
  },
  {
    id: 'hotkeys',
    title: 'Hotkeys & Vim / Leap Mode',
    titleZh: '快捷键与 Vim / Leap 模式',
    trigger: 'Alt+Space',
    category: 'feature',
    summary:
      'Global summon, Spotlight replacement, plugin hotkeys, and Vim navigation',
    summaryZh: '全局唤起、替换 Spotlight、插件快捷键及 Vim/Leap 键盘导航',
  },
  {
    id: 'sync',
    title: 'WebDAV Config Sync',
    titleZh: 'WebDAV 配置同步',
    trigger: 'Sync',
    category: 'feature',
    summary:
      'Back up and sync settings, snippets, quicklinks, and encrypted vault',
    summaryZh: '通过 WebDAV 备份并同步配置、片段、快速链接与加密保险库',
  },
  {
    id: 'permissions',
    title: 'Permissions & Sandbox',
    titleZh: '权限与沙箱',
    trigger: 'macOS TCC',
    category: 'feature',
    summary: 'macOS privacy permissions and default-deny WASM capability model',
    summaryZh: 'macOS 系统隐私权限与默认拒绝的 WASM 插件能力沙箱',
  },
  {
    id: 'web-search',
    title: 'Web Search',
    titleZh: '网页搜索',
    trigger: 'gg / ddg',
    category: 'core',
    summary:
      'Instant Google, DuckDuckGo, GitHub, Wikipedia, and YouTube search',
    summaryZh: '快速调用 Google、DuckDuckGo、GitHub、维基百科与 YouTube 搜索',
  },
  {
    id: 'calculator',
    title: 'Calculator & Units',
    titleZh: '计算器与单位换算',
    trigger: '=',
    category: 'core',
    summary:
      'Automatic inline math, unit conversions, currency, and bases via Numbat',
    summaryZh: '基于 Numbat 的自动内联数学、单位、汇率与进制计算',
  },
  {
    id: 'clipboard',
    title: 'Clipboard History',
    titleZh: '剪贴板历史',
    trigger: 'cb',
    category: 'core',
    summary:
      'Local SQLite history for text & OCR images with password exclusion',
    summaryZh: '本地 SQLite 文本与图片 OCR 历史记录，自动排除密码管理器',
  },
  {
    id: 'files',
    title: 'File Search, Browsing & Buffer',
    titleZh: '文件搜索、目录浏览与缓冲区',
    trigger: 'f / ~ / buf',
    category: 'core',
    summary:
      'Spotlight + Pinyin search, live directory browsing, Quick Look & batch buffer',
    summaryZh: 'Spotlight 与拼音文件搜索、实时目录浏览、快速查看与批量缓冲区',
  },
  {
    id: 'ai',
    title: 'AI Chat & Models',
    titleZh: 'AI 对话与模型',
    trigger: 'gpt',
    category: 'wasm',
    summary: 'Start ChatGPT, Grok, Claude, Gemini, or Perplexity with @model',
    summaryZh:
      '通过 @model 快速发起 ChatGPT、Grok、Claude、Gemini 或 Perplexity 对话',
  },
  {
    id: 'archive-compress',
    title: 'Archive & Compress',
    titleZh: '归档与压缩',
    trigger: 'zip',
    category: 'wasm',
    summary: 'Create standard or password-encrypted ZIPs and extract archives',
    summaryZh: '压缩文件/文件夹为普通或加密 ZIP，或安全解压归档',
  },
  {
    id: 'bitwarden',
    title: 'Bitwarden',
    titleZh: 'Bitwarden 密码库',
    trigger: 'bw',
    category: 'wasm',
    summary:
      'Search Bitwarden logins with current-site boost and on-demand copy',
    summaryZh: '搜索 Bitwarden 登录项，优先匹配当前网站并按需复制密码',
  },
  {
    id: 'bookmarks',
    title: 'Bookmarks',
    titleZh: '浏览器书签',
    trigger: 'bm',
    category: 'wasm',
    summary:
      'Fuzzy-search Chrome, Arc, Brave, Edge, Vivaldi & Firefox bookmarks',
    summaryZh: '模糊搜索 Chrome、Arc、Brave、Edge、Vivaldi 与 Firefox 书签',
  },
  {
    id: 'browser-history',
    title: 'Browser History',
    titleZh: '浏览器历史',
    trigger: 'hist',
    category: 'wasm',
    summary:
      'Search recent Chrome, Arc, Brave, Edge, Vivaldi, Safari & Firefox history',
    summaryZh: '搜索主流浏览器及 Safari 最近的浏览历史记录',
  },
  {
    id: 'browser-tabs',
    title: 'Browser Tabs',
    titleZh: '浏览器标签页',
    trigger: 'tab',
    category: 'wasm',
    summary: 'Find and switch directly to any open tab across running browsers',
    summaryZh: '跨浏览器搜索并直接切换到已打开的标签页',
  },
  {
    id: 'case-converter',
    title: 'Case Converter',
    titleZh: '命名格式转换',
    trigger: 'case',
    category: 'wasm',
    summary:
      'Convert text across camelCase, snake_case, PascalCase, kebab-case & more',
    summaryZh: '离线转换 camelCase、snake_case、PascalCase 等 9 种命名风格',
  },
  {
    id: 'color-picker',
    title: 'Color Picker',
    titleZh: '取色器与颜色转换',
    trigger: 'color',
    category: 'wasm',
    summary:
      'Convert HEX, RGB, HSL, OKLCH & CSS colors or sample pixels on screen',
    summaryZh: '转换 HEX、RGB、HSL、OKLCH 与 CSS 颜色，或屏幕取色',
  },
  {
    id: 'devtools',
    title: 'Devtools',
    titleZh: '开发者工具集',
    trigger: 'dev',
    category: 'wasm',
    summary: 'Offline UUID, Base64, URL encode, SHA-256, color, epoch & JSON',
    summaryZh: '离线 UUID、Base64、URL 编解码、SHA-256、时间戳与 JSON 格式化',
  },
  {
    id: 'docker-manager',
    title: 'Docker',
    titleZh: 'Docker 容器管理',
    trigger: 'dk',
    category: 'wasm',
    summary:
      'Control Docker/Podman containers & images, stream logs, and exec shell',
    summaryZh: '管理 Docker/Podman 容器与镜像、查看日志及打开交互终端',
  },
  {
    id: 'editor-projects',
    title: 'Editor Projects',
    titleZh: '编辑器项目',
    trigger: 'proj',
    category: 'wasm',
    summary:
      'Reopen recent VS Code, Cursor, Windsurf, Zed & JetBrains projects',
    summaryZh: '快速打开 VS Code、Cursor、Windsurf、Zed 与 JetBrains 最近项目',
  },
  {
    id: 'emoji',
    title: 'Emoji',
    titleZh: 'Emoji 表情',
    trigger: 'em',
    category: 'wasm',
    summary: 'Offline bilingual EN/ZH Unicode emoji and codepoint search',
    summaryZh: '离线中英文搜索 Unicode Emoji 表情与码点',
  },
  {
    id: 'github',
    title: 'GitHub',
    titleZh: 'GitHub 搜索',
    trigger: 'gh',
    category: 'wasm',
    summary: 'Search repos, issue:, pr:, or jump straight to owner/repo',
    summaryZh: '搜索 GitHub 仓库、issue:、pr: 或直达 owner/repo',
  },
  {
    id: 'hash-tools',
    title: 'Hash & Base64',
    titleZh: '哈希校验与 Base64',
    trigger: 'hash',
    category: 'wasm',
    summary: 'Stream file hashes (SHA-256/MD5/BLAKE2b/SM3), verify & Base64',
    summaryZh: '流式计算文本与文件哈希、校验摘要及 Base64 编解码',
  },
  {
    id: 'image-tools',
    title: 'Image Tools',
    titleZh: '图片工具',
    trigger: 'img',
    category: 'wasm',
    summary:
      'Scan & dewarp docs, clean red seals, convert, resize, strip EXIF & PDF',
    summaryZh: '文档扫描纠偏、去红章、格式转换、缩放、清除 EXIF 与合并 PDF',
  },
  {
    id: 'jwt-cert',
    title: 'JWT & Certificates',
    titleZh: 'JWT 与证书解析',
    trigger: 'jwt',
    category: 'wasm',
    summary: 'Decode JWT claims offline and inspect PEM/DER X.509 certificates',
    summaryZh: '离线解析 JWT 载荷并检查 PEM/DER X.509 证书详情',
  },
];
