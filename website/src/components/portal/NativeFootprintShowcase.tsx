import { useState } from 'react';
import { PLATFORM_DOWNLOADS, SPARK_RELEASE } from '../../data/site';

const PLATFORM_SPECS = {
  macos: {
    gpu: 'GPUI 0.3 · Metal',
    context: 'Finder AppleScript + Terminal proc_pidinfo + Browser Tabs',
    ocr: 'Apple Vision (zh-Hans, zh-Hant, en-US) + PDFKit + Quick Look',
    security:
      'Touch ID / Keychain ACL · Launch at Login · Atomic .app.tar.gz swap',
    blockmapBytes: '14.5 KB blockmap vs 27.2 MB signed .app.tar.gz',
    savingsPct: 82,
  },
  linux: {
    gpu: 'GPUI 0.3 · Vulkan (GNOME Wayland & X11)',
    context: 'Nautilus FileManager1 + /proc/<pid>/cwd + CDP & Firefox mozLz40',
    ocr: 'Portal Screenshot/PickColor + Tesseract OCR + pdftoppm / rsvg-convert',
    security:
      'GNOME Keyring (secret-tool) · Flatpak/Snap index · Launch at Login',
    blockmapBytes: '23.3 KB blockmap vs 45.7 MB full DEB',
    savingsPct: 79,
  },
  windows: {
    gpu: 'GPUI 0.3 · DirectX / Vulkan',
    context:
      'Explorer Shell.Application + Terminal PEB CWD + CDP & Firefox mozLz40',
    ocr: 'IShellItemImageFactory thumbnails + WinRT Windows.Media.Ocr + Win32 eyedropper',
    security:
      'Win32 Credential Manager (advapi32) · DWM tiling · Launch at Login',
    blockmapBytes: '13.8 KB blockmap vs 26.1 MB NSIS installer',
    savingsPct: 84,
  },
};

export default function NativeFootprintShowcase() {
  const [os, setOs] = useState<'macos' | 'linux' | 'windows'>('macos');
  const dl = PLATFORM_DOWNLOADS.find(p => p.id === os) ?? PLATFORM_DOWNLOADS[0];
  const spec = PLATFORM_SPECS[os];

  return (
    <div className="sp-surface overflow-hidden rounded-2xl">
      {/* Embedded Platform Switcher */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.08] bg-[#141722] px-4 py-3 sm:px-5">
        <span className="font-mono text-xs text-[#dce2f0]">
          Release {SPARK_RELEASE.tag} · {dl.arch}
        </span>

        <div
          className="inline-flex rounded-xl border border-white/[0.08] bg-[#0c0e14] p-1"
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
                p.id === os
                  ? 'bg-[#2b8cff] text-white'
                  : 'text-[#9ea4b8] hover:text-white'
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
            { label: 'Renderer', value: spec.gpu },
            { label: 'Context Engine', value: spec.context },
            { label: 'Preview & OCR', value: spec.ocr },
            { label: 'Security & Sync', value: spec.security },
          ].map(item => (
            <div
              key={item.label}
              className="rounded-xl border border-white/[0.06] bg-[#0b0e15] px-3.5 py-2.5"
            >
              <div className="font-mono text-[10.5px] uppercase tracking-wider text-[#6f7890]">
                {item.label}
              </div>
              <div className="mt-1 text-xs leading-relaxed text-[#e2e6f3]">
                {item.value}
              </div>
            </div>
          ))}
        </div>

        <div className="flex flex-col justify-between gap-4 rounded-xl border border-white/[0.07] bg-[#0b0e15] p-4">
          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <span className="font-mono text-[11px] font-semibold text-[#6ee7b7]">
                DIFFERENTIAL UPDATER
              </span>
              <span className="sp-tabular font-mono text-sm font-semibold text-white">
                -{spec.savingsPct}%
              </span>
            </div>

            <div className="h-2 w-full overflow-hidden rounded-full bg-white/[0.07]">
              <div
                className="h-full rounded-full bg-[#2b8cff] transition-all duration-300"
                style={{ width: `${100 - spec.savingsPct}%` }}
              />
            </div>

            <p className="sp-tabular font-mono text-[11px] text-[#8f98ae]">
              {spec.blockmapBytes}
            </p>
          </div>

          <div className="space-y-2 border-t border-white/[0.07] pt-3">
            <div className="font-mono text-[10.5px] uppercase tracking-wider text-[#6f7890]">
              Shipped Packages
            </div>
            <div className="space-y-1.5">
              {dl.assets.map(asset => (
                <a
                  key={asset.filename}
                  href={`${SPARK_RELEASE.downloadBase}/${asset.filename}`}
                  className="flex items-center justify-between rounded-lg border border-white/[0.07] bg-white/[0.03] px-2.5 py-1.5 text-xs text-[#dce2f0] no-underline transition-colors hover:border-[#2b8cff]/45 hover:bg-[#2b8cff]/12"
                >
                  <span className="truncate font-mono text-[11px]">
                    {asset.filename}
                  </span>
                  <span className="sp-tabular ml-2 shrink-0 font-mono text-[10.5px] text-[#8f98ae]">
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
