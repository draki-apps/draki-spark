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
  'radial-gradient(54% 58% at 22% 26%, rgba(125, 211, 252, 0.14), transparent 72%), radial-gradient(54% 58% at 80% 76%, rgba(37, 99, 235, 0.16), transparent 72%), linear-gradient(160deg, #131a29 0%, #0c111c 56%, #080b13 100%)';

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

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);

    return () => {
      document.body.style.overflow = prevOverflow;
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [open, onClose]);

  if (!open || typeof document === 'undefined') return null;

  const item = items[activeIndex] ?? items[0];

  const stepPrev = () =>
    onSelectIndex((activeIndex - 1 + items.length) % items.length);
  const stepNext = () => onSelectIndex((activeIndex + 1) % items.length);

  return createPortal(
    <div
      role="dialog"
      aria-modal="true"
      aria-label={item.tabLabel}
      data-testid="native-shot-lightbox"
      className="fixed inset-0 z-50 flex items-center justify-center bg-[#04060d]/88 p-3 backdrop-blur-md sm:p-6"
      onClick={e => {
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={e => {
        if (e.key === 'Escape') onClose();
      }}
    >
      <div className="relative flex max-h-[94vh] w-full max-w-[1060px] flex-col overflow-hidden rounded-[20px] border border-white/[0.14] bg-[#0b0f18] text-[#f4f6fb] shadow-[0_40px_110px_-20px_rgba(0,0,0,0.96),inset_0_1px_0_rgba(255,255,255,0.16)]">
        <div className="flex min-w-0 items-center justify-between gap-2 border-b border-white/[0.09] bg-[linear-gradient(180deg,rgba(24,31,48,0.94)_0%,rgba(15,20,32,0.94)_100%)] px-3.5 py-2.5 sm:px-5">
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <span className="sp-tabular shrink-0 rounded-full border border-white/[0.12] bg-white/[0.06] px-2 py-0.5 font-mono text-[11px] font-medium text-[#dce2f0]">
              {activeIndex + 1} / {items.length}
            </span>
            <span className="truncate text-[13px] font-semibold text-white sm:text-sm">
              {item.tabLabel}
            </span>
          </div>

          <div className="flex shrink-0 items-center gap-1.5 sm:gap-2">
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
                className="inline-flex h-[34px] w-[34px] cursor-pointer items-center justify-center rounded-full border border-white/[0.14] bg-white/[0.06] text-[#dce2f0] transition-colors hover:bg-white/[0.14] hover:text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#60a5fa]"
              >
                <ChevronLeft className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={stepNext}
                aria-label={copy.nextLabel}
                data-testid="lightbox-next-btn"
                className="inline-flex h-[34px] w-[34px] cursor-pointer items-center justify-center rounded-full border border-white/[0.14] bg-white/[0.06] text-[#dce2f0] transition-colors hover:bg-white/[0.14] hover:text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#60a5fa]"
              >
                <ChevronRight className="h-3.5 w-3.5" />
              </button>
            </div>

            <button
              type="button"
              onClick={onClose}
              aria-label={copy.closeLabel}
              data-testid="native-lightbox-close"
              className="inline-flex h-[34px] w-[34px] shrink-0 cursor-pointer items-center justify-center rounded-full border border-white/[0.14] bg-white/[0.06] text-[#dce2f0] transition-colors hover:bg-white/[0.14] hover:text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#60a5fa]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div
          className="relative flex flex-1 items-center justify-center overflow-auto px-3 py-3.5 sm:px-7 sm:py-5"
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

        <div className="border-t border-white/[0.09] bg-[#0d121d] px-4 py-2.5 sm:px-5">
          <p className="m-0 line-clamp-2 text-xs leading-relaxed text-[#dce2f0] sm:block sm:truncate sm:text-[13px]">
            {item.headline}
          </p>
        </div>
      </div>
    </div>,
    document.body,
  );
}
