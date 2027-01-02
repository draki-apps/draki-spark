import { Search, Sparkles } from 'lucide-react';
import {
  type CSSProperties,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { CONTEXT_PROVIDERS } from '../../data/site';
import { CONTEXT_PROVIDERS_ZH } from '../../data/site-zh';
import { withRuntimeBase } from '../../lib/urls';
import {
  FOOTER_ACTIONS_BY_CONTEXT,
  type LauncherFooterAction,
  PreviewContextIsland,
  type SimulatedContextId,
  type SimulatedContextOption,
} from './PreviewContextIsland';

const LAUNCHER_WIDTH = 820;
const LAUNCHER_HEIGHT = 522;
const WASM_CANVAS_WIDTH = 852;
const WASM_CANVAS_HEIGHT = 640;
const WASM_CROP_LEFT = 16;
const WASM_CROP_TOP = 109;
const FOOTER_ACTION_Y = 610;

function computeLauncherScale(containerWidth: number): number {
  const sidePadding = containerWidth < 640 ? 28 : 64;
  const available = Math.max(240, containerWidth - sidePadding);
  return Math.min(1, Number((available / LAUNCHER_WIDTH).toFixed(4)));
}

function buildWasmHostSrcDoc(wasmDirHref: string): string {
  return `<!doctype html><html lang="en"><head><meta charset="utf-8" /><base href="${wasmDirHref}" /><style>
html,body{margin:0;padding:0;width:100%;height:100%;overflow:hidden;background:#0d1017;color:#f4f4f6;font-family:ui-sans-serif,system-ui,-apple-system,sans-serif}
#spark-boot{position:fixed;inset:0;display:flex;align-items:center;justify-content:center;gap:10px;background:#0d1017;z-index:20;transition:opacity 180ms ease}
#spark-boot.hidden{opacity:0;pointer-events:none}
.spinner{width:18px;height:18px;border-radius:9999px;border:2px solid rgba(255,255,255,.14);border-top-color:#2b8cff;animation:spin 720ms linear infinite}
@keyframes spin{to{transform:rotate(360deg)}}.label{font-size:12px;color:#9ea4b8;font-family:ui-monospace,monospace}
</style></head><body><div id="spark-boot" role="status"><div class="spinner" aria-hidden="true"></div><span class="label">GPUI 0.3 WebAssembly</span></div><script type="module">
try{Object.defineProperty(window,'devicePixelRatio',{get:()=>1})}catch{}
import init from './app.js';
const bootEl=document.getElementById('spark-boot');let settled=false;
const notifyReady=()=>{if(settled)return;settled=true;if(bootEl){bootEl.classList.add('hidden');setTimeout(()=>bootEl.remove(),200)}window.parent?.postMessage({type:'spark-wasm-ready'},'*')};
const notifyError=(e)=>{if(settled)return;settled=true;window.parent?.postMessage({type:'spark-wasm-error',message:e instanceof Error?e.message:String(e)},'*')};
const obs=new MutationObserver(()=>{if(document.querySelector('canvas')){obs.disconnect();requestAnimationFrame(()=>requestAnimationFrame(notifyReady))}});
obs.observe(document.body,{childList:true,subtree:true});
window.addEventListener('error',(ev)=>notifyError(ev.error||ev.message));
window.addEventListener('unhandledrejection',(ev)=>notifyError(ev.reason));
init().then(()=>{if(document.querySelector('canvas'))requestAnimationFrame(()=>requestAnimationFrame(notifyReady))}).catch(notifyError);
</script></body></html>`;
}

function dispatchWasmCanvasClick(
  iframe: HTMLIFrameElement | null,
  clientX: number,
  clientY: number,
) {
  try {
    const view = iframe?.contentWindow;
    const canvas = iframe?.contentDocument?.querySelector('canvas');
    if (!canvas || !view) return;
    const init = { bubbles: true, cancelable: true, clientX, clientY, view };
    const fire = (mouseType: string, ptrType: string, buttons: number) => {
      if (typeof PointerEvent !== 'undefined') {
        canvas.dispatchEvent(
          new PointerEvent(ptrType, {
            ...init,
            pointerId: 1,
            button: 0,
            buttons,
            isPrimary: true,
          }),
        );
      }
      canvas.dispatchEvent(
        new MouseEvent(mouseType, { ...init, button: 0, buttons }),
      );
    };
    fire('mousemove', 'pointermove', 0);
    fire('mousedown', 'pointerdown', 1);
    fire('mouseup', 'pointerup', 0);
  } catch {
    // Ignore synthetic dispatch failures while iframe reloads.
  }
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
  const [footerNote, setFooterNote] = useState<string | null>(null);
  const [status, setStatus] = useState<'idle' | 'loading' | 'ready' | 'error'>(
    autoStart ? 'loading' : 'idle',
  );
  const [scale, setScale] = useState(1);

  const stageRef = useRef<HTMLDivElement>(null);
  const iframeRef = useRef<HTMLIFrameElement>(null);
  const pendingContextRef = useRef<SimulatedContextOption | null>(null);

  const wasmDirHref = withRuntimeBase(baseUrl, '/wasm-preview/');
  const fullscreenUrl = withRuntimeBase(baseUrl, '/wasm-preview/index.html');
  const hostSrcDoc = useMemo(
    () => buildWasmHostSrcDoc(wasmDirHref),
    [wasmDirHref],
  );

  const providers = zh ? CONTEXT_PROVIDERS_ZH : CONTEXT_PROVIDERS;
  const fallbackCard =
    providers.find(item => item.id === activeContext) ?? providers[0];
  const footerActions = FOOTER_ACTIONS_BY_CONTEXT[activeContext];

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
      const data = event.data;
      if (!data || typeof data !== 'object') return;
      if (data.type === 'spark-wasm-ready') {
        setStatus('ready');
        if (pendingContextRef.current) {
          const opt = pendingContextRef.current;
          setTimeout(() => {
            dispatchWasmCanvasClick(
              iframeRef.current,
              opt.canvasX,
              opt.canvasY,
            );
          }, 60);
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
      setFooterNote(null);
      pendingContextRef.current = option;
      if (status === 'ready') {
        dispatchWasmCanvasClick(
          iframeRef.current,
          option.canvasX,
          option.canvasY,
        );
      }
    },
    [status],
  );

  const handleFooterAction = useCallback(
    (action: LauncherFooterAction) => {
      setFooterNote(action.feedback);
      if (status === 'ready') {
        dispatchWasmCanvasClick(
          iframeRef.current,
          action.canvasX,
          FOOTER_ACTION_Y,
        );
      }
    },
    [status],
  );

  const handleReload = useCallback(() => {
    setStatus('loading');
    setFooterNote(null);
    setReloadNonce(n => n + 1);
  }, []);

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
              'inset 0 1px 0 rgba(255, 255, 255, 0.12), 0 36px 92px -20px rgba(0, 0, 0, 0.92), 0 0 0 1px rgba(0, 0, 0, 0.55)',
          }}
          className="relative flex flex-col overflow-hidden rounded-[22px] border border-white/[0.15] bg-[#0d1017]"
        >
          {autoStart && status !== 'error' && (
            <>
              <div className="relative h-[480px] w-full shrink-0 overflow-hidden bg-[#0d1017]">
                <iframe
                  ref={iframeRef}
                  key={reloadNonce}
                  srcDoc={hostSrcDoc}
                  title="Spark Live GPUI 0.3 WebAssembly Preview"
                  style={{
                    width: `${WASM_CANVAS_WIDTH}px`,
                    height: `${WASM_CANVAS_HEIGHT}px`,
                    left: `-${WASM_CROP_LEFT}px`,
                    top: `-${WASM_CROP_TOP}px`,
                  }}
                  className="absolute border-0 bg-[#0d1017]"
                  allow="clipboard-write"
                />
              </div>

              <div className="flex h-[42px] w-full shrink-0 items-center justify-between gap-3 border-t border-white/10 bg-[#0d1017] px-4 select-none">
                <span className="truncate font-mono text-[10.5px] text-[#8c93a6]">
                  {footerNote ??
                    (zh
                      ? 'Live GPUI 0.3 WebAssembly · 实时交互沙箱'
                      : 'Live GPUI 0.3 WebAssembly · Interactive')}
                </span>

                <div className="flex shrink-0 items-center gap-1.5">
                  {footerActions.map(action => (
                    <button
                      key={action.key}
                      type="button"
                      onClick={() => handleFooterAction(action)}
                      className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/12 bg-white/[0.06] px-2 py-1 transition-colors hover:bg-white/[0.13] focus-visible:outline-2 focus-visible:outline-[#60a5fa]"
                    >
                      <span className="rounded bg-white/10 px-1 py-0.5 font-mono text-[9.5px] leading-none font-semibold text-[#cbd5e1]">
                        {action.key}
                      </span>
                      <span className="text-[11px] leading-none font-medium text-[#eceef4]">
                        {action.label}
                      </span>
                    </button>
                  ))}
                </div>
              </div>
            </>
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
        onReload={handleReload}
        fullscreenHref={fullscreenUrl}
        status={status}
        locale={locale}
      />
    </div>
  );
}
