import { ChevronLeft, ChevronRight, Moon, Sun, X } from 'lucide-react';
import { useEffect } from 'react';
import { createPortal } from 'react-dom';
import type {
  NativeScreenshotItem,
  NativeShowcaseCopy,
} from '../../data/screenshots';
import { withRuntimeBase } from '../../lib/urls';

interface NativeScreenshotLightboxProps {
  open: boolean;
  baseUrl: string;
  items: NativeScreenshotItem[];
  activeIndex: number;
  shotTheme: 'light' | 'dark';
  copy: NativeShowcaseCopy;
  onClose: () => void;
  onSelectIndex: (nextIndex: number) => void;
  onChangeTheme: (theme: 'light' | 'dark') => void;
}

export function NativeScreenshotLightbox({
  open,
  baseUrl,
  items,
  activeIndex,
  shotTheme,
  copy,
  onClose,
  onSelectIndex,
  onChangeTheme,
}: NativeScreenshotLightboxProps) {
  useEffect(() => {
    if (!open) return;
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = prevOverflow;
    };
  }, [open]);

  if (!open || typeof document === 'undefined') return null;

  const item = items[activeIndex] ?? items[0];
  const effectiveTheme: 'light' | 'dark' =
    shotTheme === 'light' && item.light ? 'light' : 'dark';
  const asset =
    effectiveTheme === 'light' && item.light ? item.light : item.dark;
  const alt =
    effectiveTheme === 'light' && item.altLight ? item.altLight : item.altDark;

  const stepPrev = () =>
    onSelectIndex((activeIndex - 1 + items.length) % items.length);
  const stepNext = () => onSelectIndex((activeIndex + 1) % items.length);

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label={item.headline}
      data-testid="native-shot-lightbox"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/86 p-3 backdrop-blur-md sm:p-6"
      onClick={e => {
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={e => {
        if (e.key === 'Escape') onClose();
      }}
    >
      <div className="relative flex max-h-[94vh] w-full max-w-[980px] flex-col overflow-hidden rounded-2xl border border-white/15 bg-[#0d1017] text-[#f4f6fb] shadow-[0_36px_100px_-20px_rgba(0,0,0,0.95)]">
        {/* Top Modal Bar */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-white/10 bg-[#131722] px-4 py-3">
          <div className="flex min-w-0 items-center gap-2.5">
            <span className="rounded-md border border-[#34d399]/35 bg-[#34d399]/14 px-2 py-0.5 font-mono text-[11px] font-semibold text-[#6ee7b7]">
              {String(activeIndex + 1).padStart(2, '0')} /{' '}
              {String(items.length).padStart(2, '0')}
            </span>
            <span className="truncate text-sm font-semibold text-white">
              {item.tabLabel}
            </span>
            <span className="hidden font-mono text-xs text-[#8f98ae] sm:inline">
              · {asset.width}×{asset.height}
            </span>
          </div>

          <div className="flex items-center gap-2">
            {item.light && (
              <fieldset
                className="m-0 inline-flex min-w-0 items-center rounded-lg border border-white/12 bg-white/[0.04] p-0.5"
                aria-label={copy.themeGroupLabel}
              >
                <button
                  type="button"
                  onClick={() => onChangeTheme('light')}
                  aria-pressed={effectiveTheme === 'light'}
                  className={`inline-flex cursor-pointer items-center gap-1 rounded-md px-2 py-1 font-mono text-[11px] font-medium transition-colors ${
                    effectiveTheme === 'light'
                      ? 'bg-[#1a73e8] text-white'
                      : 'text-[#9ea4b8] hover:text-white'
                  }`}
                >
                  <Sun className="h-3 w-3" />
                  {copy.lightLabel}
                </button>
                <button
                  type="button"
                  onClick={() => onChangeTheme('dark')}
                  aria-pressed={effectiveTheme === 'dark'}
                  className={`inline-flex cursor-pointer items-center gap-1 rounded-md px-2 py-1 font-mono text-[11px] font-medium transition-colors ${
                    effectiveTheme === 'dark'
                      ? 'bg-[#1a73e8] text-white'
                      : 'text-[#9ea4b8] hover:text-white'
                  }`}
                >
                  <Moon className="h-3 w-3" />
                  {copy.darkLabel}
                </button>
              </fieldset>
            )}

            <button
              type="button"
              onClick={onClose}
              aria-label={copy.closeLabel}
              data-testid="native-lightbox-close"
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/14 bg-white/[0.06] px-2.5 py-1.5 font-mono text-xs font-medium text-[#dce2f0] transition-colors hover:bg-white/[0.14]"
            >
              <X className="h-3.5 w-3.5" />
              <span>{copy.closeLabel}</span>
            </button>
          </div>
        </div>

        {/* Image Stage */}
        <div
          className={`relative flex flex-1 items-center justify-center overflow-auto px-3 py-5 sm:px-10 sm:py-7 ${
            effectiveTheme === 'light'
              ? 'bg-gradient-to-br from-[#dfe6f2] via-[#edf1f9] to-[#d9e2f2]'
              : 'bg-[#080a10]'
          }`}
        >
          <button
            type="button"
            onClick={stepPrev}
            aria-label={copy.prevLabel}
            className="absolute left-2.5 z-10 inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-full border border-white/20 bg-black/60 text-white backdrop-blur-sm transition-colors hover:bg-black/80 sm:left-4 sm:h-10 sm:w-10"
          >
            <ChevronLeft className="h-5 w-5" />
          </button>

          <picture className="flex items-center justify-center">
            <source
              srcSet={withRuntimeBase(baseUrl, asset.webp)}
              type="image/webp"
            />
            <img
              src={withRuntimeBase(baseUrl, asset.png)}
              alt={alt}
              width={asset.width}
              height={asset.height}
              className="max-h-[66vh] w-auto max-w-full rounded-[16px] object-contain shadow-[0_28px_80px_-20px_rgba(0,0,0,0.75)]"
            />
          </picture>

          <button
            type="button"
            onClick={stepNext}
            aria-label={copy.nextLabel}
            className="absolute right-2.5 z-10 inline-flex h-9 w-9 cursor-pointer items-center justify-center rounded-full border border-white/20 bg-black/60 text-white backdrop-blur-sm transition-colors hover:bg-black/80 sm:right-4 sm:h-10 sm:w-10"
          >
            <ChevronRight className="h-5 w-5" />
          </button>
        </div>

        {/* Caption Footer */}
        <div className="flex flex-col justify-between gap-2 border-t border-white/10 bg-[#111520] px-4 py-3.5 sm:flex-row sm:items-center sm:px-5">
          <div className="min-w-0 space-y-0.5">
            <div className="text-sm font-semibold text-white">
              {item.headline}
            </div>
            <p className="m-0 text-xs leading-relaxed text-[#9ea4b8]">
              {item.caption}
            </p>
          </div>
          <div className="flex shrink-0 flex-wrap items-center gap-1.5">
            {item.chips.map(chip => (
              <span
                key={chip}
                className="rounded-md border border-white/10 bg-white/[0.05] px-2 py-0.5 font-mono text-[10.5px] text-[#dce2f0]"
              >
                {chip}
              </span>
            ))}
          </div>
        </div>
      </div>
    </div>,
    document.body,
  );
}
