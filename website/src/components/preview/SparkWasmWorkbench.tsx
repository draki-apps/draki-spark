import { ExternalLink, Play, RotateCw, Sparkles, Terminal } from 'lucide-react';
import { useEffect, useState } from 'react';
import { withRuntimeBase } from '../../lib/urls';

interface SparkWasmWorkbenchProps {
  baseUrl: string;
  autoStart?: boolean;
  compact?: boolean;
}

export default function SparkWasmWorkbench({
  baseUrl,
  autoStart = false,
  compact = false,
}: SparkWasmWorkbenchProps) {
  const [mounted, setMounted] = useState<boolean>(autoStart);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [status, setStatus] = useState<'idle' | 'loading' | 'ready' | 'error'>(
    autoStart ? 'loading' : 'idle',
  );
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const iframeUrl = withRuntimeBase(baseUrl, '/wasm-preview/index.html');
  const previewPageUrl = withRuntimeBase(baseUrl, '/preview/');

  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const data = event.data;
      if (!data || typeof data !== 'object') return;
      if (data.type === 'spark-wasm-ready') {
        setStatus('ready');
        setErrorMsg(null);
      } else if (data.type === 'spark-wasm-error') {
        setStatus('error');
        setErrorMsg(
          typeof data.message === 'string'
            ? data.message
            : 'WebGPU / WebGL2 initialization failed',
        );
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, []);

  const handleLaunch = () => {
    setMounted(true);
    setStatus('loading');
    setErrorMsg(null);
    setReloadNonce(n => n + 1);
  };

  const handleReload = () => {
    setMounted(true);
    setStatus('loading');
    setErrorMsg(null);
    setReloadNonce(n => n + 1);
  };

  const stageHeight = mounted
    ? compact
      ? 'h-[560px] sm:h-[640px]'
      : 'h-[580px] sm:h-[660px]'
    : compact
      ? 'min-h-[460px] sm:h-[620px]'
      : 'min-h-[540px] sm:h-[660px]';

  return (
    <div className="not-content overflow-hidden rounded-2xl border border-white/[0.1] bg-[#0e1118] text-[#f4f4f6] shadow-[0_32px_84px_-32px_rgba(0,0,0,0.95)]">
      {/* Studio Chrome Header */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.08] bg-[#131722] px-4 py-3">
        <div className="flex items-center gap-3">
          <div className="flex items-center gap-1.5" aria-hidden="true">
            <span className="h-2.5 w-2.5 rounded-full bg-white/15" />
            <span className="h-2.5 w-2.5 rounded-full bg-white/15" />
            <span className="h-2.5 w-2.5 rounded-full bg-white/15" />
          </div>
          <div className="flex items-center gap-2">
            <span className="relative flex h-2 w-2">
              {status === 'ready' && (
                <span className="sp-beacon absolute inline-flex h-full w-full rounded-full bg-[#34d399]" />
              )}
              <span
                className={`relative inline-flex h-2 w-2 rounded-full ${
                  status === 'ready'
                    ? 'bg-[#34d399]'
                    : status === 'error'
                      ? 'bg-[#f59e0b]'
                      : 'bg-[#2b8cff]'
                }`}
              />
            </span>
            <span className="font-mono text-xs font-medium text-[#dce2f0]">
              spark-web-preview · GPUI 0.3 WASM
            </span>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <span className="hidden rounded-md border border-white/[0.08] bg-white/[0.03] px-2 py-1 font-mono text-[11px] text-[#8f98ae] md:inline-block">
            {status === 'ready'
              ? 'WebGPU / WebGL2 Live'
              : status === 'loading'
                ? 'Booting wasm32...'
                : status === 'error'
                  ? 'GPU Context Error'
                  : 'wasm32-unknown-unknown'}
          </span>

          {mounted ? (
            <button
              type="button"
              onClick={handleReload}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.1] bg-white/[0.04] px-2.5 py-1.5 text-xs font-medium text-[#dce2f0] transition-colors hover:bg-white/[0.09]"
            >
              <RotateCw className="h-3.5 w-3.5" />
              Reload
            </button>
          ) : (
            <button
              type="button"
              onClick={handleLaunch}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-[#2b8cff] px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-[#1f7ef2]"
            >
              <Play className="h-3.5 w-3.5 fill-current" />
              Run Live WASM
            </button>
          )}

          {compact && (
            <a
              href={previewPageUrl}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-white/[0.04] px-2.5 py-1.5 text-xs font-medium text-[#dce2f0] no-underline transition-colors hover:bg-white/[0.09]"
            >
              Sandbox
            </a>
          )}

          <a
            href={iframeUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-white/[0.04] px-2.5 py-1.5 text-xs font-medium text-[#dce2f0] no-underline transition-colors hover:bg-white/[0.09]"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            <span className="hidden sm:inline">Fullscreen</span>
          </a>
        </div>
      </div>

      {/* Interactive Stage */}
      <div
        className={`relative w-full ${stageHeight} overflow-x-auto overflow-y-hidden bg-[#090b10]`}
      >
        {mounted ? (
          <>
            <iframe
              key={reloadNonce}
              src={iframeUrl}
              title="Spark Live GPUI 0.3 WebAssembly Preview"
              className="h-full min-w-[852px] w-full border-0 bg-[#090b10]"
              allow="clipboard-write"
            />
            {status === 'error' && errorMsg && (
              <div className="pointer-events-none absolute inset-x-4 bottom-4 flex justify-center">
                <div className="pointer-events-auto max-w-lg rounded-xl border border-[#f59e0b]/40 bg-[#17120a]/95 px-4 py-3 text-xs text-[#fde68a]">
                  {errorMsg}
                </div>
              </div>
            )}
          </>
        ) : (
          /* Authentic Liquid Glass Poster State (Instant Above-the-Fold Scale) */
          <div className="relative flex h-full w-full flex-col items-center justify-center overflow-hidden px-4 py-6">
            <div
              className="pointer-events-none absolute inset-0"
              style={{
                background:
                  'radial-gradient(58% 58% at 50% 38%, rgba(43,140,255,0.2), transparent 70%), radial-gradient(35% 35% at 76% 72%, rgba(52,211,153,0.11), transparent 70%)',
              }}
              aria-hidden="true"
            />

            {/* Mock Liquid-Glass Launcher Shell */}
            <div className="relative w-full max-w-[780px] overflow-hidden rounded-[22px] border border-white/[0.15] bg-[#10141f]/90 shadow-[0_32px_90px_-24px_rgba(0,0,0,0.95)] backdrop-blur-xl">
              {/* Search Bar */}
              <div className="flex items-center gap-3 border-b border-white/[0.08] px-4 py-3.5">
                <span className="inline-flex items-center gap-1.5 rounded-full border border-[#2b8cff]/40 bg-[#2b8cff]/18 px-2.5 py-0.5 font-mono text-xs font-semibold text-[#93c5fd]">
                  <Sparkles className="h-3 w-3" />
                  Files
                </span>
                <span className="font-mono text-sm text-[#e6eaf5]">
                  ~/projects/spark/
                </span>
                <span className="ml-auto hidden rounded-md border border-[#34d399]/30 bg-[#34d399]/14 px-2 py-0.5 font-mono text-[10px] font-semibold text-[#6ee7b7] sm:inline-block">
                  INSERT
                </span>
              </div>

              {/* Split Preview */}
              <div className="grid sm:grid-cols-[0.92fr_1.08fr]">
                <div className="space-y-1 border-b border-white/[0.08] p-2.5 sm:border-r sm:border-b-0">
                  {[
                    {
                      name: 'Cargo.toml',
                      sub: 'TOML · 6.5 KB',
                      tag: 'Active',
                      active: true,
                    },
                    {
                      name: 'release-v0.3.1.zip',
                      sub: 'ZIP · 6 entries (Safe)',
                      tag: '28.6 MB',
                      active: false,
                    },
                    {
                      name: 'SHA-256 · Cargo.toml',
                      sub: 'Crown streaming digest',
                      tag: 'Hash',
                      active: false,
                    },
                    {
                      name: 'GitHub · 482 917',
                      sub: 'TOTP · Browser matched',
                      tag: '24s',
                      active: false,
                    },
                  ].map(row => (
                    <div
                      key={row.name}
                      className={`flex items-center justify-between gap-2 rounded-xl px-3 py-2 text-left ${
                        row.active
                          ? 'border border-[#2b8cff]/35 bg-[#2b8cff]/16'
                          : 'border border-transparent'
                      }`}
                    >
                      <div className="min-w-0">
                        <div className="truncate text-xs font-medium text-[#f3f5fa]">
                          {row.name}
                        </div>
                        <div className="truncate text-[11px] text-[#8f98ae]">
                          {row.sub}
                        </div>
                      </div>
                      <span className="shrink-0 rounded bg-white/[0.07] px-1.5 py-0.5 font-mono text-[10px] text-[#b9c2d6]">
                        {row.tag}
                      </span>
                    </div>
                  ))}
                </div>

                <div className="hidden bg-white/[0.02] p-4 text-left sm:block">
                  <div className="mb-2 flex items-center gap-1.5 font-mono text-[11px] text-[#8f98ae]">
                    <span>~</span>
                    <span>›</span>
                    <span>projects</span>
                    <span>›</span>
                    <span className="text-[#dce2f0]">spark</span>
                    <span>›</span>
                    <span className="text-[#93c5fd]">Cargo.toml</span>
                  </div>
                  <pre className="m-0 overflow-hidden rounded-xl border border-white/[0.07] bg-[#0a0c12] p-3 font-mono text-[11px] leading-relaxed text-[#c9d2e5]">
                    {`[workspace.package]\nversion = "0.3.1"\nedition = "2024"\n\n[dependencies]\ngpui = "=0.3.0"\ndraki-gpui-core = "0.3.0"\nnucleo-matcher = "0.3"\nnumbat = "1.24"`}
                  </pre>
                </div>
              </div>

              {/* Footer */}
              <div className="flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.08] px-4 py-2.5">
                <span className="inline-flex items-center gap-1.5 font-mono text-[11px] text-[#8f98ae]">
                  <Terminal className="h-3.5 w-3.5 text-[#2b8cff]" />
                  Real GPUI 0.3 + Numbat + Crown + Pinyin in WebAssembly
                </span>
                <div className="flex items-center gap-1.5 font-mono text-[10px] text-[#b9c2d6]">
                  <span className="rounded border border-white/10 bg-white/[0.05] px-1.5 py-0.5">
                    Alt+1 Reveal
                  </span>
                  <span className="rounded border border-white/10 bg-white/[0.05] px-1.5 py-0.5">
                    Alt+3 Copy
                  </span>
                </div>
              </div>
            </div>

            <div className="relative mt-6 flex flex-wrap items-center justify-center gap-3">
              <button
                type="button"
                onClick={handleLaunch}
                className="sp-btn-primary cursor-pointer"
              >
                <Play className="h-4 w-4 fill-current" />
                Launch Interactive GPUI WASM
              </button>
              <a href={previewPageUrl} className="sp-btn-secondary">
                Open Fullscreen Sandbox
              </a>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
