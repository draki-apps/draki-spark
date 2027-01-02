import { ChevronLeft, ChevronRight, X } from 'lucide-react';
import { useEffect } from 'react';
import { createPortal } from 'react-dom';
import type {
  NativeScreenshotItem,
  NativeShowcaseCopy,
} from '../../data/screenshots';
import {
  SlantedThemeCompareStage,
  ThemeSplitPresetGroup,
} from './SlantedThemeCompareStage';

const LIGHTBOX_STAGE_BACKGROUND =
  'radial-gradient(54% 58% at 22% 28%, rgba(125, 211, 252, 0.16), transparent 72%), radial-gradient(54% 58% at 80% 74%, rgba(37, 99, 235, 0.18), transparent 72%), #090d16';

interface NativeScreenshotLightboxProps {
  open: boolean;
  baseUrl: string;
  items: NativeScreenshotItem[];
  activeIndex: number;
  splitPct: number;
  copy: NativeShowcaseCopy;
  onClose: () => void;
  onSelectIndex: (nextIndex: number) => void;
  onChangeSplitPct: (nextPct: number) => void;
}

export function NativeScreenshotLightbox({
  open,
  baseUrl,
  items,
  activeIndex,
  splitPct,
  copy,
  onClose,
  onSelectIndex,
  onChangeSplitPct,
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
      <div className="relative flex max-h-[94vh] w-full max-w-[1020px] flex-col overflow-hidden rounded-2xl border border-white/15 bg-[#0d1017] text-[#f4f6fb] shadow-[0_36px_100px_-20px_rgba(0,0,0,0.95)]">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-white/10 bg-[#131722] px-3.5 py-3 sm:px-5">
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <span className="shrink-0 rounded-md border border-[#34d399]/35 bg-[#34d399]/14 px-2 py-0.5 font-mono text-[11px] font-semibold text-[#6ee7b7]">
              {String(activeIndex + 1).padStart(2, '0')} /{' '}
              {String(items.length).padStart(2, '0')}
            </span>
            <span className="truncate text-sm font-semibold text-white">
              {item.tabLabel}
            </span>
            <span className="hidden font-mono text-xs text-[#8f98ae] md:inline">
              · {item.width}×{item.height}
            </span>
          </div>

          <div className="order-3 flex w-full items-center justify-between gap-2 sm:order-2 sm:w-auto sm:justify-end">
            <ThemeSplitPresetGroup
              copy={copy}
              splitPct={splitPct}
              onChangeSplitPct={onChangeSplitPct}
              testIdPrefix="lightbox"
              darkChrome
            />

            <div className="inline-flex items-center gap-1">
              <button
                type="button"
                onClick={stepPrev}
                aria-label={copy.prevLabel}
                data-testid="lightbox-prev-btn"
                className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-lg border border-white/14 bg-white/[0.06] text-[#dce2f0] transition-colors hover:bg-white/[0.14]"
              >
                <ChevronLeft className="h-4 w-4" />
              </button>
              <button
                type="button"
                onClick={stepNext}
                aria-label={copy.nextLabel}
                data-testid="lightbox-next-btn"
                className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-lg border border-white/14 bg-white/[0.06] text-[#dce2f0] transition-colors hover:bg-white/[0.14]"
              >
                <ChevronRight className="h-4 w-4" />
              </button>
            </div>
          </div>

          <button
            type="button"
            onClick={onClose}
            aria-label={copy.closeLabel}
            data-testid="native-lightbox-close"
            className="order-2 inline-flex shrink-0 cursor-pointer items-center gap-1.5 rounded-lg border border-white/14 bg-white/[0.06] px-2 py-1.5 font-mono text-xs font-medium text-[#dce2f0] transition-colors hover:bg-white/[0.14] sm:order-3 sm:px-2.5"
          >
            <X className="h-3.5 w-3.5" />
            <span className="hidden sm:inline">{copy.closeLabel}</span>
          </button>
        </div>

        <div
          className="relative flex flex-1 items-center justify-center overflow-auto px-5 pt-7 pb-5 sm:px-14 sm:pt-8 sm:pb-7"
          style={{ background: LIGHTBOX_STAGE_BACKGROUND }}
        >
          <SlantedThemeCompareStage
            baseUrl={baseUrl}
            item={item}
            copy={copy}
            splitPct={splitPct}
            onChangeSplitPct={onChangeSplitPct}
            testIdPrefix="lightbox"
            variant="lightbox"
          />
        </div>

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
