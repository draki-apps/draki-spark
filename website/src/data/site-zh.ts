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
    eyebrow: '0MS TIER-1 本地极速检索',
    title: 'p50 = 151 µs · p99 < 200 µs · 0 B 净堆留存',
    body: '通过 CountingAllocator 实测验证的本地检索管线，配合纯 Rust 零 fork macOS 应用扫描、4 MiB LRU 文件缓存、WAL frecency.sqlite（14 天衰减 + 2 次启动锁定）与 20,992 字拼音索引。',
    chips: ['151 µs p50', '0 B 堆留存', '4 MiB LRU'],
  },
  {
    eyebrow: 'ZSH 风格查询历史与幽灵补全',
    title: 'Ctrl+R 模糊历史抽屉与行内幽灵建议',
    body: '按 Ctrl+R 呼出模糊历史抽屉，Alt+↑/↓ 前缀循环浏览，Ctrl+E 或 Alt+→ 一键采纳行内幽灵补全；密码与敏感查询自动排除，不写入历史库。',
    chips: ['Ctrl+R 抽屉', 'Alt+↑/↓ 循环', 'Ctrl+E 采纳'],
  },
  {
    eyebrow: '悬浮快速笔记 (/NOTES)',
    title: '半透明 GPUI 独立窗口 + ETag WebDAV 自动同步',
    body: '独立半透明 GPUI 玻璃窗口，支持可点击 Markdown 清单、#tag 标签过滤与每日笔记（CmdOrCtrl+D）。HTTPS 密钥链 WebDAV 采用 If-Match/412 非破坏性 .conflict-*.md 冲突副本同步。',
    chips: ['/notes 窗口', 'CmdOrCtrl+D', 'If-Match / 412'],
  },
  {
    eyebrow: 'QUICK AI（BYOK + 本地 OLLAMA）',
    title: '零外发本地 Ollama 流式输出与密钥链 BYOK',
    body: '输入 gpt summarize、gpt fix 或 @ollama 直连本地 Ollama（127.0.0.1:11434）流式推理且零云端外发，或安全调用存于系统密钥链的 Anthropic / OpenAI / Gemini 密钥。',
    chips: ['gpt summarize', 'Ollama 流式', '系统密钥链'],
  },
  {
    eyebrow: 'UPDATER-PLUS 0.8.1 差分更新',
    title: 'FastCDC --changing-last 打包与原子回滚',
    body: '支持 FastCDC 差分增量更新（--changing-last）、.app.tar.zst 压缩包与防符号链接劫持的原子回滚，全程经 SHA-256 与 Ed25519 签名双重校验。',
    chips: ['updater-plus 0.8.1', '.app.tar.zst', '原子回滚'],
  },
  {
    eyebrow: '三端原生一致性与 38 个 WASM 插件',
    title: '原生 GPUI 0.3 + 默认拒绝 Wasmtime 沙箱',
    body: '编译为 macOS、Windows 10/11 与 Linux GNOME（Wayland/X11）原生二进制，静默内存约 34 MB、零 Electron；内置 38 个可独立开关的 wasm32-wasip2 插件与 45 篇离线 MDX 指南。',
    chips: ['~34 MB 内存', '38 个 WASM 插件', '单行 Tab ⇄ 切换栏'],
  },
];

export const CONTEXT_PROVIDERS_ZH: ContextProviderCard[] = [
  {
    id: 'finder',
    label: 'Finder / 资源管理器 / Files',
    source: '已选中: ~/projects/spark/Cargo.toml',
    detected: 'Finder · Shell.Application · FileManager1 · 单行 Tab ⇄ 栏',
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
    title: '扁平单行 Tab ⇄ 工具栏、实时标签页与容器',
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
    question: '0ms Tier-1 本地检索与 Zsh 风格历史补全有多快？',
    answer:
      'CountingAllocator 实测 p50 = 151 µs、p99 < 200 µs、净堆留存 0 B，结合纯 Rust 零 fork macOS 应用扫描、4 MiB LRU 文件缓存、WAL frecency.sqlite 与 20,992 字拼音索引。查询历史支持 Ctrl+R 模糊抽屉、Alt+↑/↓ 前缀循环与 Ctrl+E / Alt+→ 幽灵补全，并自动排除密码敏感记录。',
  },
  {
    question: '悬浮快速笔记（/notes）、WebDAV 同步与 Quick AI 如何保障隐私？',
    answer:
      'WebDAV 密码与 BYOK AI 密钥仅存储在 macOS 钥匙串、Windows 凭据管理器（advapi32）或 GNOME Keyring（secret-tool）中并默认强制 HTTPS。独立 /notes 窗口采用 ETag If-Match/412 非破坏性 .conflict-*.md 同步，剪贴板自动忽略密码管理器内容，Quick AI 支持 100% 离线本地 Ollama 流式输出。',
  },
  {
    question: '全部 38 个 WASM 插件都处于沙箱隔离且可按需关闭吗？',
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
    desc: '体验扁平单行 Tab ⇄ 工具切换栏（Files/rg/crate）',
  },
  { cmd: 'wx / bj', desc: '0ms 中文拼音首字母/全拼检索与 2 次启动锁定' },
  { cmd: 'sys ', desc: '行内系统开关（切换深浅色主题实时刷新 GPUI 画布）' },
  { cmd: 'Esc', desc: '进入 Vim NORMAL 模式（1-9 行跳转，A-G 底部动作）' },
];
