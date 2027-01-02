import {
  Check,
  ChevronUp,
  Code2,
  ExternalLink,
  Folder,
  Globe,
  RotateCw,
  Terminal,
} from 'lucide-react';
import { useEffect, useRef, useState } from 'react';

export type SimulatedContextId = 'finder' | 'browser' | 'terminal' | 'editor';

export interface SimulatedContextOption {
  id: SimulatedContextId;
  label: string;
  labelZh: string;
  detail: string;
  canvasX: number;
  canvasY: number;
}

export interface LauncherFooterAction {
  key: string;
  label: string;
  canvasX: number;
  feedback: string;
}

const action = (
  key: string,
  label: string,
  canvasX: number,
  feedback: string,
): LauncherFooterAction => ({ key, label, canvasX, feedback });

export const FOOTER_ACTIONS_BY_CONTEXT: Record<
  SimulatedContextId,
  readonly LauncherFooterAction[]
> = {
  finder: [
    action('Alt+1', 'Reveal', 348, 'Revealed ~/projects/spark/app in Finder'),
    action('Alt+2', 'VS Code', 454, 'Opened ~/projects/spark/app in VS Code'),
    action('Alt+3', 'Copy Path', 569, 'Copied ~/projects/spark/app'),
    action('Alt+4', 'Terminal', 683, 'Switched query to ssh'),
    action('Alt+5', 'ZIP', 780, 'Switched query to zip archive'),
  ],
  browser: [
    action('Alt+1', 'Copy', 569, 'Copied active 2FA code'),
    action('Alt+2', 'QR Code', 672, 'Generated QR matrix in preview'),
    action('Alt+3', 'Hash', 775, 'Computed cryptographic digests'),
  ],
  terminal: [
    action('Alt+1', 'Copy', 569, 'Copied 127.0.0.1:3000'),
    action('Alt+2', 'QR Code', 672, 'Generated QR matrix in preview'),
    action('Alt+3', 'Hash', 775, 'Computed cryptographic digests'),
  ],
  editor: [
    action('Alt+1', 'Reveal', 365, 'Revealed ~/projects/spark/Cargo.toml'),
    action('Alt+2', 'VS Code', 471, 'Opened Cargo.toml in VS Code'),
    action('Alt+3', 'Copy Path', 586, 'Copied ~/projects/spark/Cargo.toml'),
    action('Alt+4', 'Hash', 692, 'Computed SHA-256 / BLAKE3 digests'),
    action('Alt+5', 'ZIP', 780, 'Switched query to zip archive'),
  ],
};

export const SIMULATED_CONTEXT_OPTIONS: readonly SimulatedContextOption[] = [
  {
    id: 'finder',
    label: 'Finder',
    labelZh: 'Finder 文件',
    detail: '~/projects/spark/Cargo.toml',
    canvasX: 103,
    canvasY: 36,
  },
  {
    id: 'browser',
    label: 'Browser',
    labelZh: '浏览器标签',
    detail: 'github.com/draki-apps/spark',
    canvasX: 168,
    canvasY: 36,
  },
  {
    id: 'terminal',
    label: 'Terminal',
    labelZh: '终端目录',
    detail: 'cwd: ~/projects/spark',
    canvasX: 239,
    canvasY: 36,
  },
  {
    id: 'editor',
    label: 'VS Code',
    labelZh: 'VS Code',
    detail: 'Workspace: draki-spark',
    canvasX: 310,
    canvasY: 36,
  },
];

const CONTEXT_ICONS = {
  finder: Folder,
  browser: Globe,
  terminal: Terminal,
  editor: Code2,
} as const;

function ContextIcon({
  id,
  className,
}: {
  id: SimulatedContextId;
  className?: string;
}) {
  const Icon = CONTEXT_ICONS[id];
  return <Icon className={className} />;
}

interface PreviewContextIslandProps {
  activeContext: SimulatedContextId;
  onSelectContext: (option: SimulatedContextOption) => void;
  onReload: () => void;
  fullscreenHref: string;
  status: 'idle' | 'loading' | 'ready' | 'error';
  locale?: 'en' | 'zh';
}

export function PreviewContextIsland({
  activeContext,
  onSelectContext,
  onReload,
  fullscreenHref,
  status,
  locale = 'en',
}: PreviewContextIslandProps) {
  const zh = locale === 'zh';
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  const current =
    SIMULATED_CONTEXT_OPTIONS.find(opt => opt.id === activeContext) ??
    SIMULATED_CONTEXT_OPTIONS[0];

  useEffect(() => {
    if (!open) return;

    const onPointerDown = (e: PointerEvent) => {
      const target = e.target as Node | null;
      if (target && rootRef.current && !rootRef.current.contains(target)) {
        setOpen(false);
      }
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setOpen(false);
      }
    };

    window.addEventListener('pointerdown', onPointerDown);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  return (
    <div
      ref={rootRef}
      data-testid="preview-context-island"
      className="absolute right-3 bottom-3 z-30 select-none sm:right-4 sm:bottom-4"
    >
      {open && (
        <div
          role="dialog"
          aria-label={zh ? '切换模拟上下文' : 'Switch simulated context'}
          data-testid="preview-context-popover"
          style={{
            boxShadow:
              'inset 0 1px 0 rgba(255, 255, 255, 0.1), 0 24px 56px -12px rgba(0, 0, 0, 0.84)',
          }}
          className="absolute right-0 bottom-full mb-2 w-[276px] max-w-[calc(100vw-3rem)] rounded-[16px] border border-white/14 bg-[#121621]/95 p-1.5 text-left text-[#f4f6fb] backdrop-blur-2xl"
        >
          <div className="px-2.5 pt-1 pb-1.5 text-[11px] font-medium text-[#8f98ae]">
            {zh ? '模拟前台应用' : 'Active app context'}
          </div>

          <div className="space-y-0.5">
            {SIMULATED_CONTEXT_OPTIONS.map(option => {
              const active = option.id === activeContext;
              return (
                <button
                  key={option.id}
                  type="button"
                  data-testid={`preview-context-option-${option.id}`}
                  aria-pressed={active}
                  onClick={() => {
                    onSelectContext(option);
                    setOpen(false);
                  }}
                  className={`flex w-full cursor-pointer items-center justify-between gap-2.5 rounded-xl px-2 py-1.5 text-left transition-colors ${
                    active
                      ? 'bg-white/[0.09] text-white shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]'
                      : 'text-[#dce2f0] hover:bg-white/[0.05]'
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span
                      className={`inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border ${
                        active
                          ? 'border-[#2b8cff]/35 bg-[#2b8cff]/20 text-[#7ab8ff]'
                          : 'border-white/[0.07] bg-white/[0.035] text-[#8f98ae]'
                      }`}
                    >
                      <ContextIcon id={option.id} className="h-3.5 w-3.5" />
                    </span>
                    <div className="min-w-0">
                      <div className="truncate text-xs leading-tight font-medium">
                        {zh ? option.labelZh : option.label}
                      </div>
                      <div className="truncate font-mono text-[10px] leading-tight text-[#8f98ae]">
                        {option.detail}
                      </div>
                    </div>
                  </div>
                  {active && (
                    <Check className="mr-0.5 h-3.5 w-3.5 shrink-0 text-[#7ab8ff]" />
                  )}
                </button>
              );
            })}
          </div>
        </div>
      )}

      <div
        role="toolbar"
        aria-label={zh ? '预览控制栏' : 'Preview controls'}
        style={{
          boxShadow:
            'inset 0 1px 0 rgba(255, 255, 255, 0.1), 0 16px 38px -8px rgba(0, 0, 0, 0.72)',
        }}
        className="inline-flex h-10 items-center gap-0.5 rounded-full border border-white/14 bg-[#111520]/88 p-1 text-[#dce2f0] backdrop-blur-xl"
      >
        <button
          type="button"
          data-testid="preview-context-trigger"
          aria-expanded={open}
          aria-haspopup="dialog"
          onClick={() => setOpen(prev => !prev)}
          className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-full px-3 text-xs font-medium text-[#f4f6fb] transition-colors hover:bg-white/[0.08] focus-visible:outline-2 focus-visible:outline-[#60a5fa]"
        >
          <span
            className={`h-1.5 w-1.5 shrink-0 rounded-full ${
              status === 'ready'
                ? 'bg-[#34d399]'
                : status === 'loading'
                  ? 'animate-pulse bg-[#60a5fa]'
                  : 'bg-[#7c8499]'
            }`}
          />
          <ContextIcon id={current.id} className="h-3.5 w-3.5 text-[#7ab8ff]" />
          <span className="hidden text-[#8f98ae] sm:inline">
            {zh ? '前台' : 'Context'}
          </span>
          <span data-testid="preview-context-active-label">
            {zh ? current.labelZh : current.label}
          </span>
          <ChevronUp
            className={`h-3.5 w-3.5 text-[#8f98ae] transition-transform duration-150 ${
              open ? 'rotate-180' : ''
            }`}
          />
        </button>

        <span aria-hidden="true" className="mx-0.5 h-4 w-px bg-white/10" />

        <button
          type="button"
          data-testid="preview-reload-btn"
          onClick={onReload}
          aria-label={zh ? '重新加载预览' : 'Reload preview'}
          className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-[#aeb7cc] transition-colors hover:bg-white/[0.08] hover:text-white focus-visible:outline-2 focus-visible:outline-[#60a5fa]"
        >
          <RotateCw
            className={`h-3.5 w-3.5 ${status === 'loading' ? 'animate-spin' : ''}`}
          />
        </button>

        <a
          href={fullscreenHref}
          target="_blank"
          rel="noopener noreferrer"
          aria-label={zh ? '新窗口全屏打开' : 'Open fullscreen canvas'}
          className="inline-flex h-8 w-8 items-center justify-center rounded-full text-[#aeb7cc] no-underline transition-colors hover:bg-white/[0.08] hover:text-white focus-visible:outline-2 focus-visible:outline-[#60a5fa]"
        >
          <ExternalLink className="h-3.5 w-3.5" />
        </a>
      </div>
    </div>
  );
}
