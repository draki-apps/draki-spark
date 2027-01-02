export { PLATFORM_DOWNLOADS_ZH } from './downloads';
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
    title: '亚毫秒级瞬时检索',
    body: '应用、文件与两万字中文拼音随敲随出，支持历史指令模糊回溯，并自动跳过密码等敏感输入。',
  },
  {
    title: '私密速记与本地 AI',
    body: '悬浮笔记支持待办清单与加密 WebDAV 同步，直连本机大模型或系统密钥链，数据全程留在你手中。',
  },
  {
    title: '34 MB 纯原生轻量常驻',
    body: '直接编译为 macOS、Windows 与 Linux 原生 GPU 渲染程序，彻底告别 Electron 与后台内存膨胀。',
  },
];

export const CONTEXT_PROVIDERS_ZH: ContextProviderCard[] = [
  {
    id: 'finder',
    label: '文件',
    source: '~/projects/spark/Cargo.toml',
    detected: '访达 · 资源管理器 · GNOME 文件',
    boosted: [
      {
        trigger: 'hash',
        title: '计算选中文件的 SHA-256 校验摘要',
        badge: '文件校验',
      },
      {
        trigger: 'zip',
        title: '压缩选中文件（支持可选密码加密）',
        badge: '压缩归档',
      },
      {
        trigger: 'gpt',
        title: '使用本地 AI 快速总结选中文件内容',
        badge: '本地 AI',
      },
    ],
  },
  {
    id: 'browser',
    label: '浏览器',
    source: 'github.com/draki-apps/spark',
    detected: 'Safari · Chromium · Firefox',
    boosted: [
      {
        trigger: 'otp',
        title: '按当前网站域名自动置顶双因素验证码',
        badge: '验证码',
      },
      {
        trigger: 'qr',
        title: '即时生成当前网页的分享二维码',
        badge: '二维码',
      },
      {
        trigger: 'clip',
        title: '清除链接追踪参数并保存至快速笔记',
        badge: '净化链接',
      },
    ],
  },
  {
    id: 'terminal',
    label: '终端',
    source: 'cwd: ~/projects/spark',
    detected: 'Ghostty · Windows Terminal · Ptyxis · tmux',
    boosted: [
      {
        trigger: 'rg',
        title: '在当前终端目录内瞬时检索代码全文',
        badge: '代码搜索',
      },
      {
        trigger: 'port',
        title: '查找并一键释放被占用的本地端口',
        badge: '端口 :3000',
      },
      {
        trigger: 'dk',
        title: '启停容器或直接打开容器交互终端',
        badge: '容器管理',
      },
    ],
  },
  {
    id: 'editor',
    label: '编辑器',
    source: 'Workspace: draki-spark',
    detected: 'VS Code · Zed · Neovim',
    boosted: [
      {
        trigger: 'crate',
        title: '检查并一键升级当前工程依赖版本',
        badge: '依赖升级',
      },
      {
        trigger: 'note',
        title: '筛选跨端同步的 #work 当前项目笔记',
        badge: '项目笔记',
      },
      {
        trigger: 'snip',
        title: '在当前光标处展开常用动态代码片段',
        badge: '代码片段',
      },
    ],
  },
];

export const WORKFLOW_DECK_ZH: WorkflowDeckCard[] = [
  {
    id: 'notes-ai',
    eyebrow: '笔记 · AI · 换算',
    title: '快速笔记、本地 AI 与科学换算',
    accent: '#2b8cff',
    rows: [
      {
        trigger: 'note',
        title: '待办笔记与加密云同步',
        meta: '加密同步',
      },
      {
        trigger: 'gpt',
        title: '本地大模型与流式问答',
        meta: '本地私密',
      },
      {
        trigger: 'cb',
        title: '隐私剪贴板与离线识字',
        meta: '本地存储',
      },
      {
        trigger: '=',
        title: '科学计算、汇率与换算',
        meta: '即时换算',
      },
    ],
  },
  {
    id: 'dev',
    eyebrow: '设计与安全',
    title: '色彩对比度、文件校验、证书与 2FA',
    accent: '#10b981',
    rows: [
      {
        trigger: 'color',
        title: '无障碍对比度与取色器',
        meta: 'AAA 级',
      },
      {
        trigger: 'hash',
        title: 'SHA-256 与 BLAKE2 校验',
        meta: '校验',
      },
      {
        trigger: 'otp',
        title: '系统钥匙串双因素验证',
        meta: '钥匙串',
      },
      {
        trigger: 'jwt',
        title: '离线令牌与数字证书检视',
        meta: '离线',
      },
    ],
  },
  {
    id: 'ops',
    eyebrow: '文件与云运维',
    title: '分栏文件预览、浏览器标签页与容器',
    accent: '#f59e0b',
    rows: [
      {
        trigger: '~/',
        title: '分栏预览与目录快捷操作',
        meta: '快速预览',
      },
      {
        trigger: 'tab',
        title: '跨浏览器直达活动标签页',
        meta: '活动标签',
      },
      {
        trigger: 'dk',
        title: '容器、集群与本地端口',
        meta: '云端运维',
      },
      {
        trigger: 'ssh',
        title: '读取配置一键直连服务器',
        meta: 'SSH',
      },
    ],
  },
];

export const FAQ_ITEMS_ZH = [
  {
    question: 'Spark 依赖 Electron 或内置浏览器内核吗？',
    answer:
      '完全不依赖。Spark 基于纯 Rust 编写并直接调用系统原生 GPU 渲染，没有任何 Chromium 或 Node.js 后台进程。',
  },
  {
    question: '文件很多时，本地检索会有卡顿吗？',
    answer:
      '不会。应用、本地文件与全量中文拼音均在亚毫秒内完成本地排序，后台常驻内存仅约 34 MB。',
  },
  {
    question: '快速笔记与 AI 密钥保存在哪里？',
    answer:
      '密钥与凭据仅加密保存在 macOS 钥匙串、Windows 凭据管理器或 Linux 系统密钥环中；笔记通过 HTTPS WebDAV 同步并自动保留冲突副本。',
  },
  {
    question: '不需要的内置扩展可以单独关闭吗？',
    answer:
      '可以。全部 38 款内置扩展均运行在默认隔离的安全沙箱中，关闭后零内存与 CPU 占用。',
  },
];
