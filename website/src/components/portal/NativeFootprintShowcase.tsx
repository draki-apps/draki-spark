import { useState } from 'react';
import {
  PLATFORM_DOWNLOADS,
  PLATFORM_DOWNLOADS_ZH,
  SPARK_RELEASE,
} from '../../data/site';

interface PlatformSpec {
  gpu: string;
  context: string;
  ocr: string;
  security: string;
  deltaSummary: string;
  savingsPct: number;
}

const PLATFORM_SPECS_EN: Record<'macos' | 'linux' | 'windows', PlatformSpec> = {
  macos: {
    gpu: 'Native Metal GPU rendering · Full English & Chinese UI',
    context: 'Finder selection, active Terminal folder & open browser tabs',
    ocr: 'Quick Look spacebar preview, PDF reader & offline Apple Vision OCR',
    security: 'Touch ID Keychain protection & encrypted WebDAV notes sync',
    deltaSummary:
      'Transfers only changed blocks (~82% smaller updates) with instant rollback',
    savingsPct: 82,
  },
  linux: {
    gpu: 'Native Vulkan GPU rendering on Wayland & X11 · English & Chinese UI',
    context:
      'Files selection, active terminal working directory & open browser tabs',
    ocr: 'Desktop color picker, PDF/SVG split preview & offline screen OCR',
    security:
      'System Keyring vault, encrypted WebDAV sync & Flatpak/Snap indexing',
    deltaSummary: '23 KB incremental patch vs 45.7 MB full package download',
    savingsPct: 79,
  },
  windows: {
    gpu: 'Native DirectX & Vulkan GPU rendering · Full English & Chinese UI',
    context:
      'File Explorer selection, Windows Terminal folder & open browser tabs',
    ocr: 'High-DPI file thumbnails, screen color picker & offline Windows OCR',
    security:
      'Windows Credential Manager vault, WebDAV sync & snap window tiling',
    deltaSummary: '14 KB incremental patch vs 26.1 MB full installer download',
    savingsPct: 84,
  },
};

const PLATFORM_SPECS_ZH: Record<'macos' | 'linux' | 'windows', PlatformSpec> = {
  macos: {
    gpu: '原生 Metal GPU 硬件渲染 · 完整中英文双语界面',
    context: '自动识别访达选中文件、终端当前目录与浏览器活动标签页',
    ocr: '原生空格快速预览、PDF 分栏阅读与离线多语种屏幕识字',
    security: 'Touch ID 系统钥匙串加密保护 · 快速笔记加密 WebDAV 同步',
    deltaSummary:
      '每次升级仅下载变更数据块（节省约 82% 流量），异常自动无感回滚',
    savingsPct: 82,
  },
  linux: {
    gpu: '原生 Vulkan GPU 渲染（支持 Wayland 与 X11）· 完整中英文界面',
    context: '自动识别文件管理器选中项、终端工作目录与浏览器活动标签页',
    ocr: '桌面屏幕取色、PDF/矢量图分栏预览与离线屏幕文字识别',
    security: '系统密钥环加密托管、WebDAV 笔记同步与 Flatpak/Snap 应用发现',
    deltaSummary: '增量索引仅 23 KB（完整安装包 45.7 MB），大幅缩减升级体积',
    savingsPct: 79,
  },
  windows: {
    gpu: '原生 DirectX / Vulkan GPU 硬件渲染 · 完整中英文双语界面',
    context: '自动识别资源管理器选中文件、终端当前目录与浏览器活动标签页',
    ocr: '高分屏高清缩略图预览、屏幕取色器与离线屏幕文字识别',
    security: 'Windows 凭据管理器加密保护、WebDAV 笔记同步与桌面窗口分屏',
    deltaSummary: '增量索引仅 14 KB（完整安装包 26.1 MB），数秒完成静默升级',
    savingsPct: 84,
  },
};

export default function NativeFootprintShowcase({
  locale = 'en',
}: {
  locale?: 'en' | 'zh';
}) {
  const zh = locale === 'zh';
  const [os, setOs] = useState<'macos' | 'linux' | 'windows'>('macos');
  const downloads = zh ? PLATFORM_DOWNLOADS_ZH : PLATFORM_DOWNLOADS;
  const dl = downloads.find(p => p.id === os) ?? downloads[0];
  const spec = zh ? PLATFORM_SPECS_ZH[os] : PLATFORM_SPECS_EN[os];

  return (
    <div className="sp-surface min-w-0 overflow-hidden rounded-2xl">
      <div className="sp-card-header flex flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-5">
        <span className="sp-secondary min-w-0 truncate font-mono text-xs font-medium">
          {zh
            ? `${SPARK_RELEASE.tag} · ${dl.arch}`
            : `Release ${SPARK_RELEASE.tag} · ${dl.arch}`}
        </span>

        <div
          className="sp-inset inline-flex rounded-full p-1"
          role="tablist"
          aria-label={zh ? '选择操作系统' : 'Target operating system'}
        >
          {downloads.map(p => (
            <button
              key={p.id}
              id={`sp-os-tab-${p.id}`}
              type="button"
              role="tab"
              aria-selected={p.id === os}
              aria-controls="sp-os-tabpanel"
              onClick={() => setOs(p.id)}
              className={`cursor-pointer rounded-full px-3 py-1 text-xs font-medium transition-colors ${
                p.id === os ? 'bg-[#1a73e8] text-white' : 'sp-muted'
              }`}
            >
              {p.name}
            </button>
          ))}
        </div>
      </div>

      <div
        id="sp-os-tabpanel"
        role="tabpanel"
        aria-labelledby={`sp-os-tab-${os}`}
        className="grid gap-5 p-4 sm:p-5 md:grid-cols-[1.15fr_0.85fr]"
      >
        <div className="min-w-0 space-y-3">
          {[
            {
              label: zh ? '图形渲染与语言' : 'Renderer & Languages',
              value: spec.gpu,
            },
            {
              label: zh ? '前台窗口感知' : 'Active Window Context',
              value: spec.context,
            },
            {
              label: zh ? '文件预览与离线识字' : 'Preview & Screen OCR',
              value: spec.ocr,
            },
            {
              label: zh ? '系统密钥链与云同步' : 'Keychain & Cloud Sync',
              value: spec.security,
            },
          ].map(item => (
            <div
              key={item.label}
              className="sp-inset min-w-0 rounded-xl px-3.5 py-2.5"
            >
              <div className="sp-dim text-[11px] font-medium">{item.label}</div>
              <div className="sp-secondary mt-1 break-words text-xs leading-relaxed">
                {item.value}
              </div>
            </div>
          ))}
        </div>

        <div className="sp-inset flex min-w-0 flex-col justify-between gap-4 rounded-xl p-4">
          <div className="min-w-0 space-y-3">
            <div className="flex items-center justify-between gap-2">
              <span className="sp-eyebrow-emerald text-xs font-semibold">
                {zh ? '轻量增量更新' : 'Incremental Updates'}
              </span>
              <span className="sp-heading sp-tabular shrink-0 font-mono text-sm font-semibold">
                -{spec.savingsPct}%
              </span>
            </div>

            <div className="h-2 w-full overflow-hidden rounded-full bg-black/10 dark:bg-white/[0.07]">
              <div
                className="h-full rounded-full bg-[#1a73e8] transition-all duration-300"
                style={{ width: `${100 - spec.savingsPct}%` }}
              />
            </div>

            <p className="sp-dim break-words text-[11.5px] leading-relaxed">
              {spec.deltaSummary}
            </p>
          </div>

          <div className="sp-divider min-w-0 space-y-2 border-t pt-3">
            <div className="sp-dim text-[11px] font-medium">
              {zh ? '官方安装包' : 'Official Installers'}
            </div>
            <div className="space-y-1.5">
              {dl.assets.map(asset => (
                <a
                  key={asset.filename}
                  href={`${SPARK_RELEASE.downloadBase}/${asset.filename}`}
                  className="sp-surface sp-secondary flex min-w-0 items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-xs no-underline transition-colors hover:border-[#1a73e8]/50"
                >
                  <span className="min-w-0 truncate font-mono text-[11px]">
                    {asset.filename}
                  </span>
                  <span className="sp-dim sp-tabular shrink-0 font-mono text-[10.5px]">
                    {asset.size}
                  </span>
                </a>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
