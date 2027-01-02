import type { NativeScreenshotItem, NativeShowcaseCopy } from './screenshots';

export const NATIVE_SHOWCASE_COPY_ZH: NativeShowcaseCopy = {
  nativeBadge: '真实 macOS 原生 GPUI 实机截图',
  webBadge: '交互式网页预览',
  toolbarMeta: 'GPUI 0.3 · Metal · 100% 原生桌面实拍',
  themeGroupLabel: '实机截图主题外观',
  lightLabel: '浅色',
  darkLabel: '深色',
  dualThemeTag: '浅色 / 深色',
  darkOnlyTag: '深色实拍',
  darkOnlyNotice:
    '当前视图为深色模式实拍 — 切换至「原生毛玻璃启动器」或「三层堆叠切换器」可对比浅色与深色实机效果。',
  zoomLabel: '放大查看',
  closeLabel: '关闭 (Esc)',
  prevLabel: '上一张原生截图',
  nextLabel: '下一张原生截图',
  jumpToWebLabel: '交互式网页预览 ↓',
  keyboardHint: '← / → 切换视图 · 点击图片高清放大',
  captureCountLabel: '7 张原生实机无敏截图 · 浅色与深色',
  comparisonEyebrow: '交互式网页预览 · WASM32 浏览器实时沙箱',
  comparisonTitle: '直接在浏览器中交互体验纯 Rust 核心引擎',
  comparisonBody:
    '上方实机截图展示了真实的 macOS GPUI 原生桌面客户端（具备系统级窗口材质、64×64 原生应用图标缓存、钥匙串加密同步与深度系统集成）；下方则是将同一套纯 Rust 检索、拼音、快速笔记、Quick AI、Numbat 计算与 WCAG 对比度引擎编译至 WebGPU / WebGL2 的交互式网页预览沙箱。',
  nativeVsWebNativePill: '上方：真实 macOS 原生 GPUI 实机截图',
  nativeVsWebSandboxPill: '下方：交互式网页预览 (WASM 沙箱)',
};

export const NATIVE_SCREENSHOTS_ZH: NativeScreenshotItem[] = [
  {
    id: 'launcher-home',
    tabLabel: '原生毛玻璃启动器',
    shortLabel: '主启动器',
    badge: '浅色 / 深色 · Metal GPUI',
    headline: '0ms 本地瞬时检索、系统原生图标与全键盘动作栏',
    caption:
      '真实 macOS GPUI 0.3 原生桌面窗口：呈现清晰锐利的系统级字体渲染、64×64 原生应用图标缓存、INSERT 模式指示、底部路径面包屑以及 16 项即按即达快捷动作（⌘K、⌥1、⌥2）。',
    altLight:
      'Spark macOS 原生 GPUI 浅色模式主启动器实机截图，展示瞬时应用检索、核心工具、路径面包屑与底部快捷键',
    altDark:
      'Spark macOS 原生 GPUI 深色模式主启动器实机截图，展示瞬时应用检索、核心工具、路径面包屑与底部快捷键',
    chips: ['0ms 频率检索', '64×64 原生图标', '⌘K · ⌥1..2'],
    shortcutHint: '⌘Space 呼出 · ⌘K 动作面板',
    light: {
      webp: '/screenshots/launcher-home-light.webp',
      png: '/screenshots/launcher-home-light.png',
      width: 780,
      height: 540,
    },
    dark: {
      webp: '/screenshots/launcher-home-dark.webp',
      png: '/screenshots/launcher-home-dark.png',
      width: 780,
      height: 540,
    },
  },
  {
    id: 'context-switcher',
    tabLabel: '三层堆叠切换器',
    shortLabel: '上下文环',
    badge: '浅色 / 深色 · Tab ⇄ 工具环',
    headline: '按 Tab ⇄ 在文件、实时全文搜索与包管理间原地流转',
    caption:
      '自动锁定 ~/projects/spark 目录并提供大小写与正则过滤开关（Aa、\\b、.*、.git）；三层堆叠式工具胶囊支持按 Tab 循环切换兄弟工具，右侧同步高亮 Rust 代码匹配行并支持 ⌘Y 快速预览。',
    altLight:
      'Spark macOS 原生 GPUI 浅色模式三层堆叠上下文切换器实机截图，展示 Live Grep 实时搜索与 Rust 代码高亮预览',
    altDark:
      'Spark macOS 原生 GPUI 深色模式三层堆叠上下文切换器实机截图，展示 Live Grep 实时搜索与 Rust 代码高亮预览',
    chips: ['Tab ⇄ 4 工具环', 'Live Grep (rg)', 'Quick Look · ⌘Y'],
    shortcutHint: 'Tab ⇄ 切换 · ⌘Y 快速预览',
    light: {
      webp: '/screenshots/context-switcher-light.webp',
      png: '/screenshots/context-switcher-light.png',
      width: 780,
      height: 540,
    },
    dark: {
      webp: '/screenshots/context-switcher-dark.webp',
      png: '/screenshots/context-switcher-dark.png',
      width: 780,
      height: 540,
    },
  },
  {
    id: 'split-preview-drawer',
    tabLabel: '分栏预览与 ⌘K 抽屉',
    shortLabel: '⌘K 动作面板',
    badge: '深色实拍 · ⌘K 动作浮层',
    headline: 'Markdown 实时分栏渲染与可检索 ⌘K 快捷动作面板',
    caption:
      '左侧高速浏览工程目录树、右侧实时渲染 Markdown 文档与语法块；按下 ⌘K 即刻弹出可过滤动作抽屉，一键在 Finder 显示（⌘R）、VS Code 打开（⌥2）、复制路径（⇧⌘C）、压缩、校验 SHA-256 或添加标记。',
    altDark:
      'Spark macOS 原生 GPUI 文件分栏 Markdown 预览与 Cmd+K 可过滤快捷动作抽屉实机截图',
    chips: ['Markdown 分栏预览', '⌘K 可过滤抽屉', '⌥1..8 快捷键'],
    shortcutHint: '⌘K · ⌘R · ⇧⌘C · ⌥1..8',
    dark: {
      webp: '/screenshots/split-preview-drawer-dark.webp',
      png: '/screenshots/split-preview-drawer-dark.png',
      width: 780,
      height: 540,
    },
  },
  {
    id: 'settings-sync-zh',
    tabLabel: '原生设置与 WebDAV 同步',
    shortLabel: '设置与同步',
    badge: '原生简体中文 · 密钥链 HTTPS',
    headline: '外部 locales/*.json 语言包与系统密钥链密文同步',
    caption:
      '由外部 locales/zh-CN.json 语言包驱动的原生 GPUI 设置窗口：一站管理 41 个插件、代码片段、快速链接、标记与 HTTPS WebDAV 同步，加密的 totp_vault.enc.json 全程仅以密文同步。',
    altDark:
      'Spark macOS 原生 GPUI 简体中文设置窗口实机截图，展示 HTTPS WebDAV 配置同步与加密 TOTP 密文同步',
    chips: ['locales/zh-CN.json', 'totp_vault.enc.json 密文', 'HTTPS 密钥链'],
    shortcutHint: '⌘, 打开设置 · Esc 自动保存',
    dark: {
      webp: '/screenshots/settings-sync-zh-dark.webp',
      png: '/screenshots/settings-sync-zh-dark.png',
      width: 760,
      height: 520,
    },
  },
  {
    id: 'help-unified',
    tabLabel: '内置离线 MDX 帮助',
    shortLabel: '离线帮助',
    badge: '深色实拍 · 零联网文档',
    headline: '内嵌于设置窗口的零联网 MDX 插件与语法手册',
    caption:
      '每项核心指令与沙箱 WASM 插件均内置离线 MDX 详尽文档——涵盖触发词标签、macOS / Windows / GNOME 三端上下文采集机制与一键复制的语法示例块。',
    altDark:
      'Spark macOS 原生 GPUI 内置离线 MDX 帮助中心实机截图，展示 Live Grep 三端上下文说明与可复制语法示例',
    chips: ['内置离线 MDX 文档', '语法一键复制', '三端上下文说明'],
    shortcutHint: '内置 45+ 篇离线 MDX 指南',
    dark: {
      webp: '/screenshots/help-unified-dark.webp',
      png: '/screenshots/help-unified-dark.png',
      width: 760,
      height: 520,
    },
  },
];
