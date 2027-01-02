import { ChevronLeft, ChevronRight, Maximize2, Monitor } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import {
  NATIVE_SCREENSHOTS,
  NATIVE_SHOWCASE_COPY,
  type NativeScreenshotItem,
  type NativeShowcaseCopy,
} from '../../data/screenshots';
import {
  NATIVE_SCREENSHOTS_ZH,
  NATIVE_SHOWCASE_COPY_ZH,
} from '../../data/screenshots-zh';
import { withRuntimeBase } from '../../lib/urls';
import { NativeScreenshotLightbox } from './NativeScreenshotLightbox';
import { NativeShowcaseInspector } from './NativeShowcaseInspector';
import {
  SlantedThemeCompareStage,
  ThemeSplitPresetGroup,
} from './SlantedThemeCompareStage';

const STAGE_STUDIO_BACKGROUND =
  'radial-gradient(54% 58% at 22% 28%, rgba(125, 211, 252, 0.17), transparent 72%), radial-gradient(54% 58% at 80% 74%, rgba(37, 99, 235, 0.2), transparent 72%), linear-gradient(135deg, #1b2436 0%, #111726 52%, #0c101b 100%)';

function formatSplitRatioLabel(
  item: NativeScreenshotItem,
  roundedPct: number,
  copy: NativeShowcaseCopy,
): { prefix: string; summary: string } {
  if (roundedPct >= 99) {
    return {
      prefix: `${item.id}-light`,
      summary: `${copy.lightLabel} · ${item.width}×${item.height}`,
    };
  }
  if (roundedPct <= 1) {
    return {
      prefix: `${item.id}-dark`,
      summary: `${copy.darkLabel} · ${item.width}×${item.height}`,
    };
  }
  return {
    prefix: item.id,
    summary: `${roundedPct}% ${copy.lightLabel} / ${100 - roundedPct}% ${copy.darkLabel}`,
  };
}

function isEditableOrSliderTarget(target: HTMLElement | null): boolean {
  if (!target) return false;
  return (
    target.tagName === 'INPUT' ||
    target.tagName === 'TEXTAREA' ||
    target.tagName === 'SELECT' ||
    target.isContentEditable ||
    target.getAttribute('role') === 'slider'
  );
}

interface NativeDesktopShowcaseProps {
  baseUrl: string;
  locale?: 'en' | 'zh';
  webPreviewHref?: string;
}

export default function NativeDesktopShowcase({
  baseUrl,
  locale = 'en',
  webPreviewHref,
}: NativeDesktopShowcaseProps) {
  const zh = locale === 'zh';
  const items = zh ? NATIVE_SCREENSHOTS_ZH : NATIVE_SCREENSHOTS;
  const copy = zh ? NATIVE_SHOWCASE_COPY_ZH : NATIVE_SHOWCASE_COPY;

  const [activeIndex, setActiveIndex] = useState(0);
  const [splitPct, setSplitPct] = useState(50);
  const [lightboxOpen, setLightboxOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    for (const entry of items) {
      const imgLight = new Image();
      imgLight.src = withRuntimeBase(baseUrl, entry.lightWebp);
      const imgDark = new Image();
      imgDark.src = withRuntimeBase(baseUrl, entry.darkWebp);
    }
  }, [baseUrl, items]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isEditableOrSliderTarget(e.target as HTMLElement | null)) return;

      if (lightboxOpen && e.key === 'Escape') {
        e.preventDefault();
        setLightboxOpen(false);
        return;
      }

      const canCycleTabs =
        lightboxOpen ||
        Boolean(rootRef.current?.contains(document.activeElement));
      if (!canCycleTabs) return;

      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        setActiveIndex(prev => (prev - 1 + items.length) % items.length);
      } else if (e.key === 'ArrowRight') {
        e.preventDefault();
        setActiveIndex(prev => (prev + 1) % items.length);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [items.length, lightboxOpen]);

  const current = items[activeIndex] ?? items[0];
  const roundedPct = Math.round(splitPct);
  const readout = formatSplitRatioLabel(current, roundedPct, copy);

  const stepPrev = () =>
    setActiveIndex(prev => (prev - 1 + items.length) % items.length);
  const stepNext = () => setActiveIndex(prev => (prev + 1) % items.length);

  return (
    <div
      ref={rootRef}
      data-testid="native-desktop-showcase"
      className="not-content sp-surface overflow-hidden rounded-2xl"
    >
      <div className="sp-card-header flex flex-wrap items-center justify-between gap-2.5 px-3.5 py-3 sm:px-5">
        <div className="flex min-w-0 flex-wrap items-center gap-2.5">
          <div
            className="hidden items-center gap-1.5 sm:flex"
            aria-hidden="true"
          >
            <span className="h-2.5 w-2.5 rounded-full bg-[#ff5f57]/85" />
            <span className="h-2.5 w-2.5 rounded-full bg-[#febc2e]/85" />
            <span className="h-2.5 w-2.5 rounded-full bg-[#28c840]/85" />
          </div>

          <span className="sp-eyebrow-emerald inline-flex max-w-full items-center gap-1.5 truncate rounded-full border border-[#10b981]/35 bg-[#10b981]/12 px-2.5 py-0.5 font-mono text-[11px] font-semibold">
            <Monitor className="h-3 w-3 shrink-0" />
            <span className="truncate">{copy.nativeBadge}</span>
          </span>

          <span className="sp-dim hidden font-mono text-[11px] xl:inline">
            {copy.toolbarMeta}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <ThemeSplitPresetGroup
            copy={copy}
            splitPct={splitPct}
            onChangeSplitPct={setSplitPct}
            testIdPrefix="native"
          />

          <button
            type="button"
            data-testid="native-shot-zoom"
            onClick={() => setLightboxOpen(true)}
            className="sp-inset sp-secondary inline-flex cursor-pointer items-center gap-1.5 rounded-xl px-2.5 py-1.5 font-mono text-[11px] font-medium transition-colors hover:border-[#1a73e8]/50"
          >
            <Maximize2 className="h-3 w-3" />
            <span>{copy.zoomLabel}</span>
          </button>

          {webPreviewHref && (
            <a
              href={webPreviewHref}
              className="sp-eyebrow-blue hidden items-center gap-1 rounded-xl border border-[#2b8cff]/35 bg-[#2b8cff]/10 px-2.5 py-1.5 font-mono text-[11px] font-medium no-underline transition-colors hover:bg-[#2b8cff]/18 md:inline-flex"
            >
              {copy.jumpToWebLabel}
            </a>
          )}
        </div>
      </div>

      <div className="sp-divider border-b px-3.5 py-2.5 sm:px-5">
        <div
          className="grid grid-cols-2 gap-1.5 sm:grid-cols-3 xl:flex xl:flex-wrap xl:items-center"
          role="tablist"
          aria-label={copy.nativeBadge}
        >
          {items.map((item, idx) => {
            const active = idx === activeIndex;
            return (
              <button
                key={item.id}
                id={`sp-native-tab-${item.id}`}
                data-testid={`native-tab-${item.id}`}
                type="button"
                role="tab"
                aria-selected={active}
                aria-controls="sp-native-tabpanel"
                onClick={() => setActiveIndex(idx)}
                className={`inline-flex min-w-0 cursor-pointer items-center justify-center gap-1.5 rounded-xl border px-2.5 py-1.5 text-[11.5px] font-medium transition-colors sm:px-3 sm:text-xs xl:justify-start ${
                  active
                    ? 'border-[#1a73e8] bg-[#1a73e8] text-white shadow-sm'
                    : 'sp-inset sp-secondary hover:border-[#1a73e8]/45'
                }`}
              >
                <span className="truncate">{item.tabLabel}</span>
              </button>
            );
          })}
        </div>
      </div>

      <div
        id="sp-native-tabpanel"
        role="tabpanel"
        aria-labelledby={`sp-native-tab-${current.id}`}
        className="grid items-stretch lg:grid-cols-[minmax(0,740px)_1fr]"
      >
        <div
          className="relative flex min-w-0 flex-col items-center justify-center px-5 pt-7 pb-4 sm:px-7 sm:pt-7 sm:pb-5"
          style={{ background: STAGE_STUDIO_BACKGROUND }}
        >
          <SlantedThemeCompareStage
            baseUrl={baseUrl}
            item={current}
            copy={copy}
            splitPct={splitPct}
            onChangeSplitPct={setSplitPct}
            testIdPrefix="native"
            variant="stage"
          />

          <div className="mt-3.5 flex w-full max-w-[720px] min-w-0 items-center justify-between gap-2">
            <span
              data-testid="native-split-readout"
              className="sp-tabular min-w-0 truncate rounded-lg border border-white/12 bg-white/[0.08] px-2.5 py-1 font-mono text-[11px] text-[#dce4f5]"
            >
              <span className="hidden sm:inline">{readout.prefix} · </span>
              <span>{readout.summary}</span>
            </span>

            <div className="flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                data-testid="native-stage-zoom-btn"
                onClick={() => setLightboxOpen(true)}
                aria-label={`${copy.zoomLabel}: ${current.headline}`}
                className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-lg border border-white/15 bg-white/[0.08] text-white transition-colors hover:bg-white/[0.16]"
              >
                <Maximize2 className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                data-testid="native-prev-btn"
                onClick={stepPrev}
                aria-label={copy.prevLabel}
                className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-lg border border-white/15 bg-white/[0.08] text-white transition-colors hover:bg-white/[0.16]"
              >
                <ChevronLeft className="h-4 w-4" />
              </button>
              <button
                type="button"
                data-testid="native-next-btn"
                onClick={stepNext}
                aria-label={copy.nextLabel}
                className="inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-lg border border-white/15 bg-white/[0.08] text-white transition-colors hover:bg-white/[0.16]"
              >
                <ChevronRight className="h-4 w-4" />
              </button>
            </div>
          </div>
        </div>

        <NativeShowcaseInspector
          items={items}
          activeIndex={activeIndex}
          copy={copy}
          onSelectIndex={setActiveIndex}
        />
      </div>

      <NativeScreenshotLightbox
        open={lightboxOpen}
        baseUrl={baseUrl}
        items={items}
        activeIndex={activeIndex}
        splitPct={splitPct}
        copy={copy}
        onClose={() => setLightboxOpen(false)}
        onSelectIndex={setActiveIndex}
        onChangeSplitPct={setSplitPct}
      />
    </div>
  );
}
