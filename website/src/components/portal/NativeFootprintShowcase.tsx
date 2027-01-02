import { useState } from 'react';
import { PLATFORM_DOWNLOADS, SPARK_RELEASE } from '../../data/site';

const PLATFORM_SPECS = {
  macos: {
    gpu: 'GPUI 0.3 · Metal + locales/*.json i18n',
    context: 'Finder AppleScript + Terminal proc_pidinfo + Browser Tabs',
    ocr: 'Apple Vision (zh-Hans, zh-Hant, en-US) + PDFKit + Quick Look',
    security:
      'Touch ID Keychain · ETag WebDAV (/notes) · updater-plus 0.8.1 atomic rollback',
    blockmapBytes: 'updater-plus 0.8.1 FastCDC (--changing-last · .app.tar.zst)',
    savingsPct: 82,
  },
  linux: {
    gpu: 'GPUI 0.3 · Vulkan (GNOME Wayland & X11) + locales/*.json i18n',
    context: 'Nautilus FileManager1 + /proc/<pid>/cwd + CDP & Firefox mozLz40',
    ocr: 'Portal Screenshot/PickColor + Tesseract OCR + pdftoppm / rsvg-convert',
    security:
      'GNOME Keyring (secret-tool) · HTTPS WebDAV Sync · Flatpak/Snap index',
    blockmapBytes: '23.3 KB blockmap vs 45.7 MB full DEB',
    savingsPct: 79,
  },
  windows: {
    gpu: 'GPUI 0.3 · DirectX / Vulkan + locales/*.json i18n',
    context:
      'Explorer Shell.Application + Terminal PEB CWD + CDP & Firefox mozLz40',
    ocr: 'IShellItemImageFactory thumbnails + WinRT Windows.Media.Ocr + Win32 eyedropper',
    security:
      'Win32 Credential Manager (advapi32) · HTTPS WebDAV Sync · DWM tiling',
    blockmapBytes: '13.8 KB blockmap vs 26.1 MB NSIS installer',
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
  const dl = PLATFORM_DOWNLOADS.find(p => p.id === os) ?? PLATFORM_DOWNLOADS[0];
  const spec = PLATFORM_SPECS[os];

  return (
    <div className="sp-surface overflow-hidden rounded-2xl">
      <div className="sp-card-header flex flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-5">
        <span className="sp-secondary font-mono text-xs font-medium">
          Release {SPARK_RELEASE.tag} · {dl.arch}
        </span>

        <div
          className="sp-inset inline-flex rounded-xl p-1"
          role="tablist"
          aria-label="Target operating system"
        >
          {PLATFORM_DOWNLOADS.map(p => (
            <button
              key={p.id}
              id={`sp-os-tab-${p.id}`}
              type="button"
              role="tab"
              aria-selected={p.id === os}
              aria-controls="sp-os-tabpanel"
              onClick={() => setOs(p.id)}
              className={`cursor-pointer rounded-lg px-3 py-1 text-xs font-medium transition-colors ${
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
        className="grid gap-5 p-5 md:grid-cols-[1.15fr_0.85fr]"
      >
        <div className="space-y-3">
          {[
            { label: zh ? '渲染与国际化' : 'Renderer & i18n', value: spec.gpu },
            {
              label: zh ? '前台上下文引擎' : 'Context Engine',
              value: spec.context,
            },
            { label: zh ? '预览与离线 OCR' : 'Preview & OCR', value: spec.ocr },
            {
              label: zh ? '密钥链与 WebDAV 同步' : 'Security & WebDAV Sync',
              value: spec.security,
            },
          ].map(item => (
            <div key={item.label} className="sp-inset rounded-xl px-3.5 py-2.5">
              <div className="sp-dim font-mono text-[10.5px] uppercase tracking-wider">
                {item.label}
              </div>
              <div className="sp-secondary mt-1 text-xs leading-relaxed">
                {item.value}
              </div>
            </div>
          ))}
        </div>

        <div className="sp-inset flex flex-col justify-between gap-4 rounded-xl p-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <span className="sp-eyebrow-emerald font-mono text-[11px] font-semibold">
                {zh ? '差分增量更新' : 'DIFFERENTIAL UPDATER'}
              </span>
              <span className="sp-heading sp-tabular font-mono text-sm font-semibold">
                -{spec.savingsPct}%
              </span>
            </div>

            <div className="h-2 w-full overflow-hidden rounded-full bg-black/10 dark:bg-white/[0.07]">
              <div
                className="h-full rounded-full bg-[#1a73e8] transition-all duration-300"
                style={{ width: `${100 - spec.savingsPct}%` }}
              />
            </div>

            <p className="sp-dim sp-tabular font-mono text-[11px]">
              {spec.blockmapBytes}
            </p>
          </div>

          <div className="sp-divider space-y-2 border-t pt-3">
            <div className="sp-dim font-mono text-[10.5px] uppercase tracking-wider">
              {zh ? '官方安装包' : 'Shipped Packages'}
            </div>
            <div className="space-y-1.5">
              {dl.assets.map(asset => (
                <a
                  key={asset.filename}
                  href={`${SPARK_RELEASE.downloadBase}/${asset.filename}`}
                  className="sp-surface sp-secondary flex items-center justify-between rounded-lg px-2.5 py-1.5 text-xs no-underline transition-colors hover:border-[#1a73e8]/50"
                >
                  <span className="truncate font-mono text-[11px]">
                    {asset.filename}
                  </span>
                  <span className="sp-dim sp-tabular ml-2 shrink-0 font-mono text-[10.5px]">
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
