import {
  ArrowLeftRight,
  ExternalLink,
  Layers,
  Play,
  RotateCw,
  Sparkles,
  Terminal,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { withRuntimeBase } from '../../lib/urls';

interface SparkWasmWorkbenchProps {
  baseUrl: string;
  autoStart?: boolean;
  compact?: boolean;
  locale?: 'en' | 'zh';
}

export default function SparkWasmWorkbench({
  baseUrl,
  autoStart = false,
  compact = false,
  locale = 'en',
}: SparkWasmWorkbenchProps) {
  const [mounted, setMounted] = useState<boolean>(autoStart);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [status, setStatus] = useState<'idle' | 'loading' | 'ready' | 'error'>(
    autoStart ? 'loading' : 'idle',
  );
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const zh = locale === 'zh';
  const iframeUrl = withRuntimeBase(baseUrl, '/wasm-preview/index.html');
  const previewPageUrl = withRuntimeBase(
    baseUrl,
    zh ? '/zh/preview/' : '/preview/',
  );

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
      ? 'h-[580px] sm:h-[650px]'
      : 'h-[600px] sm:h-[670px]'
    : compact
      ? 'min-h-[480px] sm:h-[630px]'
      : 'min-h-[540px] sm:h-[660px]';

  return (
    <div className="not-content overflow-hidden rounded-2xl border border-black/12 bg-[#0e1118] text-[#f4f4f6] shadow-[0_32px_84px_-32px_rgba(0,0,0,0.85)] dark:border-white/[0.1]">
      {/* Studio Chrome Header */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.08] bg-[#131722] px-4 py-3">
        <div className="flex items-center gap-3">
          <div className="flex items-center gap-1.5" aria-hidden="true">
            <span className="h-2.5 w-2.5 rounded-full bg-white/15" />
            <span className="h-2.5 w-2.5 rounded-full bg-white/15" />
            <span className="h-2.5 w-2.5 rounded-full bg-white/15" />
          </div>
          <div className="flex flex-wrap items-center gap-2">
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
            <span className="rounded-full border border-[#2b8cff]/35 bg-[#2b8cff]/14 px-2.5 py-0.5 font-mono text-[11px] font-semibold text-[#93c5fd]">
              {zh ? '交互式网页预览' : 'Interactive Web Preview'}
            </span>
            <span className="hidden font-mono text-xs font-medium text-[#dce2f0] sm:inline">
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
              {zh ? '重新加载' : 'Reload'}
            </button>
          ) : (
            <button
              type="button"
              onClick={handleLaunch}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-[#1a73e8] px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-[#155fc4]"
            >
              <Play className="h-3.5 w-3.5 fill-current" />
              {zh ? '运行 WASM 预览' : 'Run Live WASM'}
            </button>
          )}

          {compact && (
            <a
              href={previewPageUrl}
              className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-white/[0.04] px-2.5 py-1.5 text-xs font-medium text-[#dce2f0] no-underline transition-colors hover:bg-white/[0.09]"
            >
              {zh ? '沙箱页' : 'Sandbox'}
            </a>
          )}

          <a
            href={iframeUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.1] bg-white/[0.04] px-2.5 py-1.5 text-xs font-medium text-[#dce2f0] no-underline transition-colors hover:bg-white/[0.09]"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            <span className="hidden sm:inline">
              {zh ? '全屏' : 'Fullscreen'}
            </span>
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
          /* Authentic Liquid Glass Poster State with Stacked Context Switcher */
          <div className="relative flex h-full w-full flex-col items-center justify-center overflow-hidden px-4 py-6">
            <div
              className="pointer-events-none absolute inset-0"
              style={{
                background:
                  'radial-gradient(58% 58% at 50% 38%, rgba(43,140,255,0.2), transparent 70%), radial-gradient(35% 35% at 76% 72%, rgba(52,211,153,0.11), transparent 70%)',
              }}
              aria-hidden="true"
            />

            <div className="relative w-full max-w-[780px] overflow-hidden rounded-[22px] border border-white/[0.15] bg-[#10141f]/90 shadow-[0_32px_90px_-24px_rgba(0,0,0,0.95)] backdrop-blur-xl">
              {/* Search Bar */}
              <div className="flex items-center gap-3 px-4 pt-3.5 pb-2">
                <span className="inline-flex items-center gap-1.5 rounded-full border border-[#2b8cff]/40 bg-[#2b8cff]/18 px-2.5 py-0.5 font-mono text-xs font-semibold text-[#93c5fd]">
                  <Sparkles className="h-3 w-3" />
                  Quick Notes
                </span>
                <span className="font-mono text-sm text-[#e6eaf5]">
                  note #work
                </span>
                <span className="ml-auto hidden rounded-md border border-[#34d399]/30 bg-[#34d399]/14 px-2 py-0.5 font-mono text-[10px] font-semibold text-[#6ee7b7] sm:inline-block">
                  INSERT
                </span>
              </div>

              {/* Explicit Stacked Layered Context Switcher */}
              <div className="flex flex-wrap items-center gap-2 border-b border-white/[0.08] px-4 pb-2.5">
                <Layers className="h-3.5 w-3.5 text-[#60a5fa]" />
                <span className="rounded-full border border-white/12 bg-white/[0.06] px-2.5 py-0.5 text-[11px] text-[#b4b9c4]">
                  All Notes
                </span>
                <span className="relative inline-flex">
                  <span className="absolute inset-0 translate-x-1 translate-y-1 rounded-full border border-white/10 bg-white/[0.06]" />
                  <span className="absolute inset-0 translate-x-0.5 translate-y-0.5 rounded-full border border-white/14 bg-white/[0.1]" />
                  <span className="relative inline-flex items-center gap-1.5 rounded-full border border-[#5ca9ff]/55 bg-[#1e293b] px-2.5 py-0.5 text-[11px] font-semibold text-[#f8fafc]">
                    <span className="h-1.5 w-1.5 rounded-full bg-[#5ca9ff]" />
                    #work
                  </span>
                </span>
                <span className="rounded-full border border-white/12 bg-white/[0.06] px-2.5 py-0.5 text-[11px] text-[#b4b9c4]">
                  #release
                </span>
                <span className="rounded-full border border-white/12 bg-white/[0.06] px-2.5 py-0.5 text-[11px] text-[#b4b9c4]">
                  #ai
                </span>
                <span className="inline-flex items-center gap-1 rounded-md border border-white/14 bg-white/[0.08] px-1.5 py-0.5 font-mono text-[10px] font-semibold text-[#dce2f0]">
                  Tab
                  <ArrowLeftRight className="h-2.5 w-2.5 text-[#60a5fa]" />
                </span>
                <span className="font-mono text-[10px] text-[#8f95a3]">
                  4 tools
                </span>
              </div>

              {/* Split Preview */}
              <div className="grid sm:grid-cols-[0.95fr_1.05fr]">
                <div className="space-y-1 border-b border-white/[0.08] p-2.5 sm:border-r sm:border-b-0">
                  {[
                    {
                      name: 'Ship Spark v0.4 Showcase',
                      sub: '#work #release · WebDAV HTTPS',
                      tag: '#work',
                      active: true,
                    },
                    {
                      name: '14.63:1 · WCAG AAA Pass',
                      sub: '#1E293B vs #FFFFFF · AA/AAA',
                      tag: 'Contrast',
                      active: false,
                    },
                    {
                      name: 'gpt summarize · Local Ollama',
                      sub: 'qwen2.5-coder:7b · Keychain BYOK',
                      tag: 'Quick AI',
                      active: false,
                    },
                    {
                      name: '512  (= 128 * 4)',
                      sub: 'Numbat 0ms Calculator · Pinyin wx',
                      tag: 'Calc',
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
                  <div className="mb-2 flex items-center justify-between font-mono text-[11px] text-[#8f98ae]">
                    <span className="text-[#dce2f0]">notes/ship-v0-4.md</span>
                    <span className="text-[#6ee7b7]">Keychain · HTTPS</span>
                  </div>
                  <pre className="m-0 overflow-hidden rounded-xl border border-white/[0.07] bg-[#0a0c12] p-3 font-mono text-[11px] leading-relaxed text-[#c9d2e5]">
                    {`---\ntags: [work, release]\nsync: WebDAV HTTPS (conflict-safe)\n---\n- [x] Stacked Tab ⇄ Context Switcher\n- [x] Quick Notes + Quick AI (@ollama)\n- [x] = 128 * 4 & WCAG #1e293b vs #fff`}
                  </pre>
                </div>
              </div>

              {/* Footer */}
              <div className="flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.08] px-4 py-2.5">
                <span className="inline-flex items-center gap-1.5 font-mono text-[11px] text-[#8f98ae]">
                  <Terminal className="h-3.5 w-3.5 text-[#2b8cff]" />
                  {zh
                    ? '真实 GPUI 0.3 + 快速笔记 + Quick AI + WCAG 对比度 + 拼音 WASM'
                    : 'Real GPUI 0.3 + Quick Notes + Quick AI + WCAG Contrast + Pinyin'}
                </span>
                <div className="flex items-center gap-1.5 font-mono text-[10px] text-[#b9c2d6]">
                  <span className="rounded border border-white/10 bg-white/[0.05] px-1.5 py-0.5">
                    Tab ⇄
                  </span>
                  <span className="rounded border border-white/10 bg-white/[0.05] px-1.5 py-0.5">
                    Alt+1 Copy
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
                {zh
                  ? '启动交互式 GPUI WASM 预览'
                  : 'Launch Interactive GPUI WASM'}
              </button>
              <a
                href={previewPageUrl}
                className="inline-flex items-center justify-center rounded-xl border border-white/20 bg-white/[0.06] px-5 py-2.5 text-sm font-medium text-white no-underline transition-colors hover:bg-white/[0.12]"
              >
                {zh ? '打开独立预览页' : 'Open Fullscreen Sandbox'}
              </a>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
