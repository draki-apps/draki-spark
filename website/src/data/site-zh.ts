export {
  NATIVE_SCREENSHOTS_ZH,
  NATIVE_SHOWCASE_COPY_ZH,
} from './screenshots-zh';

import type {
  ContextProviderCard,
  FlagshipPillar,
  WorkflowDeckCard,
} from './site';

export const FLAGSHIP_PILLARS_ZH: FlagshipPillar[] = [
  {
    eyebrow: '三端原生 GPUI 桌面体验',
    title: 'macOS · Windows 10/11 · Linux GNOME (Wayland / X11)',
    body: '通过 Draki 将 TSX 提前编译为原生 Rust GPUI 0.3 渲染树（Metal / DirectX / Vulkan）。具备 64×64 原生图标缓存、跨平台粘贴恢复与约 34 MB 静默内存占用，零 Electron / Node 运行时。',
    chips: ['Metal · DX · Vulkan', 'Wayland 与 X11', '~34 MB 内存'],
  },
  {
    eyebrow: '0MS 瞬时检索与 SQLITE 频率引擎',
    title: '本地内存索引、汉字拼音检索与 2 次连续启动锁定',
    body: '内存常驻 WAL 模式 frecency.sqlite 快照，结合 14 天指数衰减与 2 次连续命中关键词锁定，0ms 检索应用、20,992 字无调拼音、Numbat 计算器（= 128 * 4）、书签与文件。',
    chips: ['frecency.sqlite', '内置 pinyin.bin', '= 128 * 4'],
  },
  {
    eyebrow: '快速笔记与跨设备 WEBDAV 同步',
    title: '系统密钥链保护的冲突安全 Markdown 速记本',
    body: '输入 note、note #work 或 note ship v0.4 即可捕获与按标签过滤 Markdown 笔记并实时分栏预览；WebDAV 强制 HTTPS 传输，凭据仅存于系统密钥链且支持冲突安全合并。',
    chips: ['note #work', 'HTTPS WebDAV', '系统密钥链'],
  },
  {
    eyebrow: 'QUICK AI（BYOK + 本地 OLLAMA）',
    title: '零云端外发的本地 Ollama 或密钥链 BYOK 模型',
    body: '支持 gpt summarize、gpt fix 与 @ollama 前缀指令：既可直连本地 Ollama（127.0.0.1:11434）完成离线推理，也可安全调用存于系统密钥链的 Anthropic / OpenAI / Gemini 密钥。',
    chips: ['gpt summarize', 'gpt fix', '@ollama 本地推理'],
  },
  {
    eyebrow: '隐私剪贴板 OCR 与 37 个 WASM 插件',
    title: '密码管理器自动排除 + 默认拒绝 Wasmtime 沙箱',
    body: 'WAL SQLite 剪贴板自动过滤 1Password / Bitwarden 等敏感标记，并调用 Apple Vision、WinRT 与 Tesseract 提取截图文字；内置 37 个可独立开关的 wasm32-wasip2 沙箱插件。',
    chips: ['密码自动排除', 'Vision · WinRT OCR', '37 个 WASM 插件'],
  },
  {
    eyebrow: '堆叠式上下文切换器与外部 JSON 国际化',
    title: '显式分层 Tab ⇄ 工具卡组与 locales/*.json 语言包',
    body: '搜索栏下方提供层叠式兄弟工具胶囊切换器（按 Tab ⇄ 在 Files / Live Grep / Crates / Notes 间循环），配套外部 locales/en.json、locales/zh-CN.json 与 45 篇离线 MDX 指南。',
    chips: ['Tab ⇄ 层叠切换', 'locales/*.json', '45 篇离线指南'],
  },
];

export const CONTEXT_PROVIDERS_ZH: ContextProviderCard[] = [
  {
    id: 'finder',
    label: 'Finder / 资源管理器 / Files',
    source: '已选中: ~/projects/spark/Cargo.toml',
    detected: 'Finder · Shell.Application · FileManager1 · Tab ⇄ 卡组',
    headline: '直接处理当前选中文件并一键切换兄弟工具',
    boosted: [
      {
        trigger: 'hash',
        title: 'SHA-256 / MD5 / SM3 单遍流式校验 (< 16 MiB)',
        badge: 'Crown',
      },
      {
        trigger: 'zip',
        title: '压缩选中文件（支持 -p 加密与防压缩炸弹）',
        badge: 'ZIP 安全',
      },
      {
        trigger: 'gpt',
        title: '使用本地 Ollama 或 BYOK 总结当前选中文件',
        badge: 'Quick AI',
      },
    ],
  },
  {
    id: 'browser',
    label: '活动浏览器标签页',
    source: '当前标签页: github.com/draki-apps/spark',
    detected: 'AppleScript · Chromium CDP · Firefox mozLz40',
    headline: '自动匹配当前站点 2FA 验证码、二维码与净链剪藏',
    boosted: [
      {
        trigger: 'otp',
        title: 'GitHub · 482 917（按域名自动置顶）',
        badge: '当前站点',
      },
      {
        trigger: 'qr',
        title: '实时生成当前标签页纯 Rust 二维码矩阵',
        badge: '自动同步',
      },
      {
        trigger: 'clip',
        title: '剥离 utm_*/fbclid 追踪参数并保存至笔记',
        badge: '纯净链接',
      },
    ],
  },
  {
    id: 'terminal',
    label: '终端与 tmux',
    source: 'cwd: ~/projects/spark (Ghostty / wt / Ptyxis)',
    detected: 'proc_pidinfo · Win32 PEB · /proc/<pid>/cwd + tmux',
    headline: '将实时全文搜索与容器运维锚定到当前工作目录',
    boosted: [
      {
        trigger: 'rg',
        title: 'ripgrep 自动锁定当前终端工作目录实时检索',
        badge: 'Live Grep',
      },
      {
        trigger: 'port',
        title: '排查监听中的 TCP/UDP 端口并安全释放',
        badge: ':3000',
      },
      {
        trigger: 'dk',
        title: '启停 Docker/Podman 容器或一键进入终端',
        badge: 'Docker',
      },
    ],
  },
  {
    id: 'editor',
    label: '代码编辑器',
    source: '工作区: draki-spark (VS Code)',
    detected: 'Cargo.toml 与 package.json 感知 + Tab ⇄ 环',
    headline: '一键升级依赖、检索 #work 笔记与插入代码片段',
    boosted: [
      {
        trigger: 'crate',
        title: '原地检查并一键更新 Cargo.toml 过期依赖',
        badge: 'crates.io',
      },
      {
        trigger: 'note',
        title: '按 #work 过滤经 WebDAV 同步的工程速记',
        badge: 'Markdown',
      },
      {
        trigger: 'snip',
        title: '导入 VS Code / Neovim JSONC 动态占位符片段',
        badge: '填空...',
      },
    ],
  },
];

export const WORKFLOW_DECK_ZH: WorkflowDeckCard[] = [
  {
    id: 'notes-ai',
    eyebrow: '笔记 · AI · 剪贴板',
    title: 'Markdown 速记、本地 Ollama 与离线 OCR',
    accent: '#2b8cff',
    rows: [
      {
        trigger: 'note',
        title: '#tag 标签速记与 HTTPS WebDAV 冲突安全同步',
        meta: '密钥链',
      },
      {
        trigger: 'gpt',
        title: 'summarize / fix 与 @ollama 本地离线推理',
        meta: 'BYOK/本地',
      },
      {
        trigger: 'cb',
        title: '自动排除密码管理器的剪贴板与截图 OCR',
        meta: 'SQLite WAL',
      },
      {
        trigger: '=',
        title: 'Numbat 科学计算与单位换算 (= 128 * 4)',
        meta: '0ms 计算',
      },
    ],
  },
  {
    id: 'dev',
    eyebrow: '开发者与无障碍设计',
    title: 'WCAG 对比度、密码学哈希、JWT 与 2FA',
    accent: '#10b981',
    rows: [
      {
        trigger: 'color',
        title: 'WCAG 2.1 对比度校验 (#1e293b vs #ffffff) 与 OKLCH',
        meta: 'AAA 14.6:1',
      },
      {
        trigger: 'hash',
        title: '流式计算 SHA-256、MD5、BLAKE2b 与国密 SM3',
        meta: 'Crown',
      },
      {
        trigger: 'otp',
        title: '系统密钥链 / 凭据管理器 / GNOME Keyring 2FA',
        meta: 'WebDAV',
      },
      {
        trigger: 'jwt',
        title: '纯离线 JWT 载荷解码与 X.509 证书检视',
        meta: '本地安全',
      },
    ],
  },
  {
    id: 'ops',
    eyebrow: '文件 · 浏览器 · 云原生运维',
    title: '层叠 Tab ⇄ 工具切换、实时标签页与容器',
    accent: '#f59e0b',
    rows: [
      {
        trigger: '~/',
        title: '分栏预览 + Tab ⇄ 切换 (Files / rg / crate)',
        meta: 'Cmd+Y 预览',
      },
      {
        trigger: 'tab',
        title: 'AppleScript / CDP / Firefox mozLz40 活动标签页',
        meta: '7 款浏览器',
      },
      {
        trigger: 'dk',
        title: '容器启停、K8s 上下文切换与端口清理',
        meta: 'DevOps',
      },
      {
        trigger: 'ssh',
        title: '递归解析 ~/.ssh/config 与 ProxyJump 直连',
        meta: '终端直达',
      },
    ],
  },
];

export const FAQ_ITEMS_ZH = [
  {
    question: 'Spark 在桌面端依赖 Electron 或 JavaScript 运行时吗？',
    answer:
      '完全不依赖。Draki 在编译期将 TSX 视图编译为原生 Rust GPUI 0.3 代码，并通过 draki-plugin-i18n 加载外部 locales/en.json 与 locales/zh-CN.json 语言包，无任何 Chromium 或 Node 进程。',
  },
  {
    question: '0ms 本地检索与 SQLite Frecency 频率排序是如何工作的？',
    answer:
      'Spark 在内存中维护 WAL 模式 frecency.sqlite 快照，使模糊检索与 20,992 字中文拼音匹配保持 0ms 零阻塞，同时融合 14 天半衰期权重与“连续 2 次启动即锁定关键词首位”的确定性体验。',
  },
  {
    question: '快速笔记、WebDAV 同步与 Quick AI 如何保障隐私与密钥安全？',
    answer:
      'WebDAV 密码与 BYOK AI 密钥仅存储在 macOS 钥匙串、Windows 凭据管理器（advapi32）或 GNOME Keyring（secret-tool）中并默认强制 HTTPS。快速笔记支持冲突安全 Markdown 同步，剪贴板自动忽略密码管理器内容，Quick AI 原生支持 100% 离线 Ollama。',
  },
  {
    question: '全部 37 个 WASM 插件都处于沙箱隔离且可按需关闭吗？',
    answer:
      '是的。每个 wasm32-wasip2 插件运行在受内存上限、epoch 超时中断、作用域路径与默认拒绝 DNS SSRF 白名单约束的 Wasmtime 组件沙箱中；关闭后零代码执行、零资源占用。',
  },
];

export const PREVIEW_CHEAT_SHEET_ZH = [
  { cmd: 'note #work', desc: '按 #tag 标签过滤快速笔记并预览 WebDAV 状态' },
  { cmd: 'note ship v0.4', desc: '在浏览器 WASM 沙箱中实时新建 Markdown 速记' },
  {
    cmd: 'gpt summarize',
    desc: 'Quick AI 上下文摘要（BYOK 密钥链 + 本地 Ollama）',
  },
  { cmd: 'gpt fix', desc: 'Quick AI 错误诊断修复与剪贴板改写预览' },
  { cmd: '= 128 * 4', desc: 'Numbat 科学计算与单位换算引擎（= 512）' },
  {
    cmd: '#1e293b vs #ffffff',
    desc: 'WCAG 2.1 AA/AAA 色彩对比度审计（14.63:1）',
  },
  {
    cmd: '~/projects/spark/',
    desc: '体验层叠式 Tab ⇄ 上下文切换器（Files/rg/crate）',
  },
  { cmd: 'wx / bj', desc: '0ms 中文拼音首字母/全拼检索与 2 次启动锁定' },
  { cmd: 'sys ', desc: '行内系统开关（切换深浅色主题实时刷新 GPUI 画布）' },
  { cmd: 'Esc', desc: '进入 Vim NORMAL 模式（1-9 行跳转，A-G 底部动作）' },
];
