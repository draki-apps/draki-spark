import {
  createScreenshotItem,
  type NativeScreenshotItem,
  type NativeShowcaseCopy,
} from './screenshots';

export const NATIVE_SHOWCASE_COPY_ZH: NativeShowcaseCopy = {
  nativeBadge: '真实 macOS 原生 GPUI 实机截图',
  webBadge: '交互式网页预览',
  toolbarMeta: 'GPUI 0.3 · Metal',
  themeGroupLabel: '实机截图亮色与暗色斜线对比切换',
  lightLabel: '亮色',
  splitLabel: '对比',
  darkLabel: '暗色',
  dualThemeTag: '亮色 ↔ 暗色 · 780×540',
  sliderAriaLabel: '拖动斜向分割线对比亮色与暗色模式',
  dragHintLabel: '拖动斜线对比',
  zoomLabel: '放大查看',
  closeLabel: '关闭 (Esc)',
  prevLabel: '上一张原生截图',
  nextLabel: '下一张原生截图',
  jumpToWebLabel: '交互式网页预览 ↓',
  keyboardHint: '拖动斜线或按 ← / → 微调对比',
  captureCountLabel: '12 张英文实机截图 · 6 组亮色 / 暗色配对',
  comparisonEyebrow: '交互式网页预览 · WASM32 浏览器实时沙箱',
  comparisonTitle: '直接在浏览器中交互体验纯 Rust 核心引擎',
  comparisonBody:
    "上方实机截图展示了真实的 macOS GPUI 原生桌面客户端（具备系统级窗口材质、64×64 原生应用图标缓存、'a–'z 全局单键书签 Marks、Leap 全键盘瞬移激活、原生 PDF 分栏预览与扁平单行 Tab ⇄ 工具切换栏）；下方则是将同一套纯 Rust 检索、拼音、快速笔记、Quick AI、Numbat 计算与 WCAG 对比度引擎编译至 WebGPU / WebGL2 的交互式网页预览沙箱。",
  nativeVsWebNativePill: '上方：真实 macOS 原生 GPUI 实机截图',
  nativeVsWebSandboxPill: '下方：交互式网页预览 (WASM 沙箱)',
};

export const NATIVE_SCREENSHOTS_ZH: NativeScreenshotItem[] = [
  createScreenshotItem({
    id: 'launcher-home',
    tabLabel: '原生主启动器',
    shortLabel: '主启动器',
    badge: '亮色 ↔ 暗色 · Metal GPUI',
    headline: '0ms 本地瞬时检索、系统原生图标与全键盘动作栏',
    caption:
      '真实 macOS GPUI 0.3 原生桌面窗口：呈现清晰锐利的系统级字体渲染、64×64 原生应用图标缓存、INSERT 模式指示、底部路径面包屑以及 16 项即按即达快捷动作（⌘K、⌥1、⌥2）。',
    altLight:
      'Spark macOS 原生 GPUI 亮色模式主启动器英文实机截图，展示瞬时应用检索、核心工具、路径面包屑与底部快捷键',
    altDark:
      'Spark macOS 原生 GPUI 暗色模式主启动器英文实机截图，展示瞬时应用检索、核心工具、路径面包屑与底部快捷键',
    chips: ['0ms 频率检索', '64×64 原生图标', '⌘K · ⌥1..2'],
    shortcutHint: '⌘Space 呼出 · ⌘K 动作面板',
    lightWebp: '/screenshots/launcher-home-light.webp',
    lightPng: '/screenshots/launcher-home-light.png',
    darkWebp: '/screenshots/launcher-home-dark.webp',
    darkPng: '/screenshots/launcher-home-dark.png',
  }),
  createScreenshotItem({
    id: 'marks',
    tabLabel: 'Marks 单键书签',
    shortLabel: 'Marks',
    badge: "亮色 ↔ 暗色 · 'a–z 全局单键直达",
    headline: "按 'a–'z 单键瞬移直达高频文件、工程目录与常用应用",
    caption:
      "用 m + a–z 将核心文档、代码源文件、项目文件夹或桌面应用绑定至单字母书签，随时按下 'a–'z 即可一键瞬移至 architecture.md、engine.rs 或 ~/projects/spark，按 ⌫ 即可快速移除。",
    altLight:
      "Spark macOS 原生 GPUI 亮色模式 Marks 全局单键书签英文实机截图，展示 'a-'z 单键直达文件、目录与应用",
    altDark:
      "Spark macOS 原生 GPUI 暗色模式 Marks 全局单键书签英文实机截图，展示 'a-'z 单键直达文件、目录与应用",
    chips: ["'a–'z 单键直达", '文件 · 目录 · 应用', 'm + a–z 绑定'],
    shortcutHint: "' + a–z 瞬移 · m + a–z 绑定 · ⌫ 移除",
    lightWebp: '/screenshots/marks-light.webp',
    lightPng: '/screenshots/marks-light.png',
    darkWebp: '/screenshots/marks-dark.webp',
    darkPng: '/screenshots/marks-dark.png',
  }),
  createScreenshotItem({
    id: 'leap-active',
    tabLabel: 'Leap 瞬移激活',
    shortLabel: 'Leap 瞬移',
    badge: '亮色 ↔ 暗色 · Vim NORMAL 瞬移',
    headline: '单键直达左侧目录行、右侧文件预览项与底部快捷动作',
    caption:
      '轻按 Esc 进入 NORMAL Leap 瞬移激活态：左侧结果自动浮现 1–6 数字跳转角标，右侧目录预览同步亮起 T、U、O、P、Z 字母定位键，底部动作栏映射为 A–G 单键瞬发指令。',
    altLight:
      'Spark macOS 原生 GPUI 亮色模式 Leap 键盘瞬移激活实机截图，展示 1-6 行跳转角标、T-Z 预览定位键与 A-G 底部动作键',
    altDark:
      'Spark macOS 原生 GPUI 暗色模式 Leap 键盘瞬移激活实机截图，展示 1-6 行跳转角标、T-Z 预览定位键与 A-G 底部动作键',
    chips: ['Esc NORMAL 瞬移', '1–6 + T–Z 角标', 'A · S · D · F · G'],
    shortcutHint: 'Esc 激活 · 1–6 跳行 · A–G 动作',
    lightWebp: '/screenshots/leap-active-light.webp',
    lightPng: '/screenshots/leap-active-light.png',
    darkWebp: '/screenshots/leap-active-dark.webp',
    darkPng: '/screenshots/leap-active-dark.png',
  }),
  createScreenshotItem({
    id: 'file-preview-pdf',
    tabLabel: 'PDF 文件预览',
    shortLabel: 'PDF 预览',
    badge: '亮色 ↔ 暗色 · 原生 PDF 渲染',
    headline: '非阻塞主线程的原生高清 PDF 分栏预览与快速翻页',
    caption:
      '在右侧分栏直接以原生 GPU 清晰度渲染多页 PDF 架构文档，内置快速翻页（Page 1 / 3）、页面尺寸指示（1024 × 640）以及一键唤起系统 Quick Look（⌘Y），全程双手不离键盘。',
    altLight:
      'Spark macOS 原生 GPUI 亮色模式原生 PDF 文件预览实机截图，展示多页 PDF 分栏渲染、页码切换与 Quick Look 快捷键',
    altDark:
      'Spark macOS 原生 GPUI 暗色模式原生 PDF 文件预览实机截图，展示多页 PDF 分栏渲染、页码切换与 Quick Look 快捷键',
    chips: ['原生 PDF 分栏', 'Page 1 / 3 翻页', 'Quick Look · ⌘Y'],
    shortcutHint: '⌘Y 快速预览 · ‹ / › 翻页',
    lightWebp: '/screenshots/file-preview-pdf-light.webp',
    lightPng: '/screenshots/file-preview-pdf-light.png',
    darkWebp: '/screenshots/file-preview-pdf-dark.webp',
    darkPng: '/screenshots/file-preview-pdf-dark.png',
  }),
  createScreenshotItem({
    id: 'split-preview-drawer',
    tabLabel: '分栏与 ⌘K 抽屉',
    shortLabel: '⌘K 动作面板',
    badge: '亮色 ↔ 暗色 · 分栏预览与 ⌘K 抽屉',
    headline: 'Markdown 实时分栏渲染与可检索 ⌘K 快捷动作面板',
    caption:
      '左侧高速浏览工程目录树、右侧实时渲染 Markdown 文档与语法块；按下 ⌘K 即刻弹出可过滤动作抽屉，一键在 Finder 显示（⌘R）、VS Code 打开（⌥2）、复制路径（⇧⌘C）、压缩、校验 SHA-256 或添加标记。',
    altLight:
      'Spark macOS 原生 GPUI 亮色模式文件分栏 Markdown 预览与 Cmd+K 可过滤快捷动作抽屉实机截图',
    altDark:
      'Spark macOS 原生 GPUI 暗色模式文件分栏 Markdown 预览与 Cmd+K 可过滤快捷动作抽屉实机截图',
    chips: ['Markdown 分栏预览', '⌘K 可过滤抽屉', '⌥1..8 快捷键'],
    shortcutHint: '⌘K · ⌘R · ⇧⌘C · ⌥1..8',
    lightWebp: '/screenshots/split-preview-drawer-light.webp',
    lightPng: '/screenshots/split-preview-drawer-light.png',
    darkWebp: '/screenshots/split-preview-drawer-dark.webp',
    darkPng: '/screenshots/split-preview-drawer-dark.png',
  }),
  createScreenshotItem({
    id: 'context-switcher',
    tabLabel: 'Tab ⇄ 工具切换栏',
    shortLabel: '工具切换栏',
    badge: '亮色 ↔ 暗色 · 扁平单行 Tab ⇄ 胶囊栏',
    headline: '扁平单行 Tab 胶囊切换栏，原地流转文件、全文搜索与包管理',
    caption:
      '自动锁定 ~/projects/spark 目录并提供大小写与正则过滤开关（Aa、\\b、.*、.git）；扁平单行 Tab / Shift+Tab 胶囊栏支持在 Files、Live Grep、Package Registry 与 npm 间瞬时切换，右侧同步高亮 Rust 匹配代码并支持 ⌘Y 预览。',
    altLight:
      'Spark macOS 原生 GPUI 亮色模式扁平单行 Tab 工具切换栏实机截图，展示 Live Grep 实时搜索与 Rust 代码高亮预览',
    altDark:
      'Spark macOS 原生 GPUI 暗色模式扁平单行 Tab 工具切换栏实机截图，展示 Live Grep 实时搜索与 Rust 代码高亮预览',
    chips: ['扁平单行 Tab ⇄ 栏', 'Live Grep (rg)', 'Quick Look · ⌘Y'],
    shortcutHint: 'Tab / ⇧Tab 切换 · ⌘Y 快速预览',
    lightWebp: '/screenshots/context-switcher-light.webp',
    lightPng: '/screenshots/context-switcher-light.png',
    darkWebp: '/screenshots/context-switcher-dark.webp',
    darkPng: '/screenshots/context-switcher-dark.png',
  }),
];
