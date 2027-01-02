import { Search, Sparkles } from 'lucide-react';
import {
  type CSSProperties,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import { CONTEXT_PROVIDERS } from '../../data/site';
import { CONTEXT_PROVIDERS_ZH } from '../../data/site-zh';
import { withRuntimeBase } from '../../lib/urls';
import {
  PreviewContextIsland,
  type SimulatedContextId,
  type SimulatedContextOption,
} from './PreviewContextIsland';

const LAUNCHER_WIDTH = 820;
const LAUNCHER_HEIGHT = 516;

function computeLauncherScale(containerWidth: number): number {
  const sidePadding = containerWidth < 640 ? 28 : 64;
  const available = Math.max(240, containerWidth - sidePadding);
  return Math.min(1, Number((available / LAUNCHER_WIDTH).toFixed(4)));
}

interface SparkWasmWorkbenchProps {
  baseUrl: string;
  autoStart?: boolean;
  locale?: 'en' | 'zh';
}

export default function SparkWasmWorkbench({
  baseUrl,
  autoStart = true,
  locale = 'en',
}: SparkWasmWorkbenchProps) {
  const zh = locale === 'zh';
  const [reloadNonce, setReloadNonce] = useState(0);
  const [activeContext, setActiveContext] =
    useState<SimulatedContextId>('finder');
  const [status, setStatus] = useState<'idle' | 'loading' | 'ready' | 'error'>(
    autoStart ? 'loading' : 'idle',
  );
  const [scale, setScale] = useState(1);

  const stageRef = useRef<HTMLDivElement>(null);
  const iframeRef = useRef<HTMLIFrameElement>(null);
  const pendingContextRef = useRef<SimulatedContextId | null>(null);

  const fullscreenUrl = withRuntimeBase(baseUrl, '/wasm-preview/index.html');
  const embedUrl = `${fullscreenUrl}?embed=1`;

  const providers = zh ? CONTEXT_PROVIDERS_ZH : CONTEXT_PROVIDERS;
  const fallbackCard =
    providers.find(item => item.id === activeContext) ?? providers[0];

  useEffect(() => {
    const el = stageRef.current;
    if (!el || typeof window === 'undefined') return;
    const update = () => {
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0) return;
      const next = computeLauncherScale(rect.width);
      setScale(prev => (Math.abs(prev - next) < 0.001 ? prev : next));
    };
    update();
    if (typeof ResizeObserver === 'undefined') {
      window.addEventListener('resize', update);
      return () => window.removeEventListener('resize', update);
    }
    const observer = new ResizeObserver(update);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      if (
        iframeRef.current?.contentWindow &&
        event.source !== iframeRef.current.contentWindow
      ) {
        return;
      }
      const data = event.data;
      if (!data || typeof data !== 'object') return;
      if (data.type === 'spark-wasm-ready') {
        setStatus('ready');
        if (pendingContextRef.current) {
          iframeRef.current?.contentWindow?.postMessage(
            {
              type: 'spark-set-context',
              context: pendingContextRef.current,
            },
            '*',
          );
          pendingContextRef.current = null;
        }
      } else if (data.type === 'spark-wasm-error') {
        setStatus('error');
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, []);

  const handleSelectContext = useCallback(
    (option: SimulatedContextOption) => {
      setActiveContext(option.id);
      if (status === 'ready') {
        iframeRef.current?.contentWindow?.postMessage(
          { type: 'spark-set-context', context: option.id },
          '*',
        );
      } else {
        pendingContextRef.current = option.id;
      }
    },
    [status],
  );

  const handleReset = useCallback(() => {
    setActiveContext('finder');
    pendingContextRef.current = null;
    if (status === 'ready' && iframeRef.current?.contentWindow) {
      iframeRef.current.contentWindow.postMessage(
        { type: 'spark-reset-preview' },
        '*',
      );
    } else {
      setStatus('loading');
      setReloadNonce(n => n + 1);
    }
  }, [status]);

  const scaledWidth = Math.round(LAUNCHER_WIDTH * scale);
  const scaledHeight = Math.round(LAUNCHER_HEIGHT * scale);
  const stageStyle: CSSProperties = {
    minHeight: `${Math.max(316, scaledHeight + (scale < 0.72 ? 104 : 128))}px`,
  };

  return (
    <div
      ref={stageRef}
      data-testid="spark-preview-stage"
      style={stageStyle}
      className="not-content relative flex w-full flex-col items-center justify-center overflow-hidden rounded-[24px] border border-slate-900/14 bg-[#0b0e16] px-3.5 pt-7 pb-[72px] text-[#f4f4f6] shadow-[0_28px_64px_-24px_rgba(15,23,42,0.28)] sm:px-8 sm:pt-11 sm:pb-[84px] dark:border-white/[0.1] dark:shadow-[0_36px_90px_-28px_rgba(0,0,0,0.9)]"
    >
      <div
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            'radial-gradient(54% 50% at 50% 45%, rgba(43, 140, 255, 0.16), rgba(43, 140, 255, 0.03) 58%, transparent 78%), linear-gradient(180deg, rgba(255, 255, 255, 0.03) 0%, transparent 24%, rgba(0, 0, 0, 0.24) 100%)',
        }}
        aria-hidden="true"
      />
      <div
        className="pointer-events-none absolute inset-0"
        style={{
          backgroundImage:
            'radial-gradient(rgba(255, 255, 255, 0.11) 1px, transparent 1px)',
          backgroundSize: '20px 20px',
          maskImage:
            'radial-gradient(ellipse 68% 64% at 50% 46%, black 18%, transparent 80%)',
          WebkitMaskImage:
            'radial-gradient(ellipse 68% 64% at 50% 46%, black 18%, transparent 80%)',
        }}
        aria-hidden="true"
      />

      <div
        style={{ width: `${scaledWidth}px`, height: `${scaledHeight}px` }}
        className="relative z-10 shrink-0"
      >
        <div
          style={{
            width: `${LAUNCHER_WIDTH}px`,
            height: `${LAUNCHER_HEIGHT}px`,
            transform: scale < 1 ? `scale(${scale})` : undefined,
            transformOrigin: 'top left',
            boxShadow:
              '0 36px 92px -20px rgba(0, 0, 0, 0.92), 0 0 0 1px rgba(255, 255, 255, 0.12)',
          }}
          className="relative flex flex-col overflow-hidden rounded-[22px] bg-[#090b10]"
        >
          {autoStart && status !== 'error' && (
            <iframe
              ref={iframeRef}
              key={reloadNonce}
              src={embedUrl}
              title="Spark Live GPUI 0.3 WebAssembly Preview"
              className="h-full w-full border-0 bg-[#090b10]"
              allow="clipboard-write"
            />
          )}

          {status === 'error' && (
            <div
              data-testid="spark-preview-fallback"
              className="flex h-full w-full flex-col justify-between bg-[#0d1017] p-5"
            >
              <div className="space-y-3">
                <div className="flex items-center gap-3 rounded-full border border-white/10 bg-white/[0.04] px-4 py-2.5">
                  <Search className="h-4 w-4 text-[#8f98ae]" />
                  <span className="font-mono text-sm text-[#dce2f0]">
                    {fallbackCard.source}
                  </span>
                  <span className="ml-auto inline-flex items-center gap-1.5 rounded-full border border-[#2b8cff]/35 bg-[#2b8cff]/15 px-2.5 py-0.5 font-mono text-[11px] font-semibold text-[#93c5fd]">
                    <Sparkles className="h-3 w-3" />
                    {fallbackCard.label}
                  </span>
                </div>

                <div className="space-y-2 pt-2">
                  {fallbackCard.boosted.map((row, idx) => (
                    <div
                      key={row.trigger}
                      className={`flex items-center justify-between rounded-xl border px-4 py-3 ${
                        idx === 0
                          ? 'border-[#2b8cff]/40 bg-[#2b8cff]/15'
                          : 'border-white/[0.07] bg-white/[0.025]'
                      }`}
                    >
                      <div className="flex items-center gap-3">
                        <span className="rounded-lg border border-white/10 bg-[#090b10] px-2.5 py-1 font-mono text-xs font-semibold text-[#93c5fd]">
                          {row.trigger}
                        </span>
                        <span className="text-sm font-medium text-[#f4f6fb]">
                          {row.title}
                        </span>
                      </div>
                      <span className="rounded-md bg-white/[0.07] px-2 py-0.5 font-mono text-xs text-[#cbd5e1]">
                        {row.badge}
                      </span>
                    </div>
                  ))}
                </div>
              </div>

              <div className="flex items-center justify-between border-t border-white/10 pt-3 font-mono text-xs text-[#8f98ae]">
                <span>{fallbackCard.detected}</span>
                <span>Tab ⇄ · ⌘K</span>
              </div>
            </div>
          )}
        </div>
      </div>

      <PreviewContextIsland
        activeContext={activeContext}
        onSelectContext={handleSelectContext}
        onReset={handleReset}
        fullscreenHref={fullscreenUrl}
        status={status}
        locale={locale}
      />
    </div>
  );
}
