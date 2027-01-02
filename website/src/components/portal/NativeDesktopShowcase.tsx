import { ChevronLeft, ChevronRight, Maximize2 } from 'lucide-react';
import {
  type CSSProperties,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import {
  NATIVE_SCREENSHOTS,
  NATIVE_SHOWCASE_COPY,
} from '../../data/screenshots';
import {
  NATIVE_SCREENSHOTS_ZH,
  NATIVE_SHOWCASE_COPY_ZH,
} from '../../data/screenshots-zh';
import { withRuntimeBase } from '../../lib/urls';
import { NativeScreenshotLightbox } from './NativeScreenshotLightbox';
import {
  SlantedThemeCompareStage,
  ThemeSplitPresetGroup,
} from './SlantedThemeCompareStage';

const STAGE_AMBIENT_GLOW =
  'radial-gradient(50% 56% at 22% 24%, rgba(56, 189, 248, 0.2), transparent 72%), radial-gradient(50% 56% at 78% 78%, rgba(37, 99, 235, 0.22), transparent 72%)';

const STAGE_BEZEL_SURFACE =
  'radial-gradient(56% 62% at 20% 22%, rgba(125, 211, 252, 0.14), transparent 70%), radial-gradient(54% 60% at 82% 78%, rgba(37, 99, 235, 0.16), transparent 72%), linear-gradient(155deg, #161e2e 0%, #0e1421 54%, #0a0e17 100%)';

type TabScrollCue = 'init' | 'none' | 'left' | 'right' | 'both';

const TAB_MASK_STYLES: Record<
  Exclude<TabScrollCue, 'init' | 'none'>,
  CSSProperties
> = {
  right: {
    maskImage:
      'linear-gradient(to right, #000 0%, #000 calc(100% - 36px), transparent 100%)',
    WebkitMaskImage:
      'linear-gradient(to right, #000 0%, #000 calc(100% - 36px), transparent 100%)',
  },
  left: {
    maskImage:
      'linear-gradient(to right, transparent 0%, #000 36px, #000 100%)',
    WebkitMaskImage:
      'linear-gradient(to right, transparent 0%, #000 36px, #000 100%)',
  },
  both: {
    maskImage:
      'linear-gradient(to right, transparent 0%, #000 28px, #000 calc(100% - 28px), transparent 100%)',
    WebkitMaskImage:
      'linear-gradient(to right, transparent 0%, #000 28px, #000 calc(100% - 28px), transparent 100%)',
  },
};

function resolveTabScrollCue(
  track: HTMLElement,
): Exclude<TabScrollCue, 'init'> {
  const maxScroll = track.scrollWidth - track.clientWidth;
  if (maxScroll <= 4) return 'none';
  const canLeft = track.scrollLeft > 4;
  const canRight = track.scrollLeft < maxScroll - 4;
  if (canLeft && canRight) return 'both';
  if (canLeft) return 'left';
  if (canRight) return 'right';
  return 'none';
}

const ICON_BTN_CLASS =
  'inline-flex cursor-pointer items-center justify-center rounded-full border border-slate-900/14 bg-white text-slate-700 shadow-[0_1px_2px_rgba(15,23,42,0.06)] transition-colors hover:border-[#1a73e8]/45 hover:bg-slate-100 hover:text-slate-950 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1a73e8] dark:border-white/[0.15] dark:bg-white/[0.05] dark:text-[#dce2f0] dark:shadow-none dark:hover:border-[#60a5fa]/55 dark:hover:bg-white/[0.1] dark:hover:text-white dark:focus-visible:outline-[#60a5fa]';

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
}

export default function NativeDesktopShowcase({
  baseUrl,
  locale = 'en',
}: NativeDesktopShowcaseProps) {
  const zh = locale === 'zh';
  const items = zh ? NATIVE_SCREENSHOTS_ZH : NATIVE_SCREENSHOTS;
  const copy = zh ? NATIVE_SHOWCASE_COPY_ZH : NATIVE_SHOWCASE_COPY;

  const [activeIndex, setActiveIndex] = useState(0);
  const [splitPct, setSplitPct] = useState(50);
  const [lightboxOpen, setLightboxOpen] = useState(false);
  const [tabScrollCue, setTabScrollCue] = useState<TabScrollCue>('init');
  const rootRef = useRef<HTMLDivElement>(null);
  const tabListRef = useRef<HTMLDivElement>(null);
  const hasMountedRef = useRef(false);

  const syncTabScrollCue = useCallback(() => {
    const track = tabListRef.current;
    if (!track) return;
    const next = resolveTabScrollCue(track);
    setTabScrollCue(prev => (prev === next ? prev : next));
  }, []);

  useEffect(() => {
    for (const entry of items) {
      const imgLight = new Image();
      imgLight.src = withRuntimeBase(baseUrl, entry.lightWebp);
      const imgDark = new Image();
      imgDark.src = withRuntimeBase(baseUrl, entry.darkWebp);
    }
  }, [baseUrl, items]);

  useEffect(() => {
    const track = tabListRef.current;
    if (!track) return;
    syncTabScrollCue();

    let cancelled = false;
    const ro =
      typeof ResizeObserver !== 'undefined'
        ? new ResizeObserver(() => syncTabScrollCue())
        : null;
    ro?.observe(track);

    if (typeof document !== 'undefined' && 'fonts' in document) {
      document.fonts.ready.then(() => {
        if (!cancelled) syncTabScrollCue();
      });
    }

    return () => {
      cancelled = true;
      ro?.disconnect();
    };
  }, [syncTabScrollCue]);

  useEffect(() => {
    if (!hasMountedRef.current) {
      hasMountedRef.current = true;
      return;
    }
    const track = tabListRef.current;
    if (!track || track.scrollWidth <= track.clientWidth) {
      syncTabScrollCue();
      return;
    }
    const activeBtn = track.children[activeIndex] as HTMLElement | undefined;
    if (!activeBtn) return;
    const targetLeft =
      activeBtn.offsetLeft - (track.clientWidth - activeBtn.offsetWidth) / 2;
    const reduced = window.matchMedia(
      '(prefers-reduced-motion: reduce)',
    ).matches;
    track.scrollTo({
      left: Math.max(0, targetLeft),
      behavior: reduced ? 'auto' : 'smooth',
    });
    if (reduced) syncTabScrollCue();
  }, [activeIndex, syncTabScrollCue]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isEditableOrSliderTarget(e.target as HTMLElement | null)) return;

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
  const tabMaskStyle =
    tabScrollCue !== 'init' && tabScrollCue !== 'none'
      ? TAB_MASK_STYLES[tabScrollCue]
      : undefined;

  const stepPrev = () =>
    setActiveIndex(prev => (prev - 1 + items.length) % items.length);
  const stepNext = () => setActiveIndex(prev => (prev + 1) % items.length);

  return (
    <div
      ref={rootRef}
      data-testid="native-desktop-showcase"
      className="not-content mx-auto w-full max-w-[980px] min-w-0"
    >
      <div className="mb-2 flex w-full min-w-0 flex-col gap-2 sm:mb-3.5 sm:flex-row sm:items-center sm:justify-between sm:gap-3">
        <div className="relative flex h-[36px] w-full min-w-0 items-center rounded-full border border-slate-900/12 bg-slate-900/[0.04] backdrop-blur-md sm:h-[38px] sm:w-auto sm:max-w-full dark:border-white/[0.14] dark:bg-white/[0.05]">
          <div
            ref={tabListRef}
            role="tablist"
            aria-label={copy.showcaseHeading}
            onScroll={syncTabScrollCue}
            style={tabMaskStyle}
            className={`relative flex h-full w-full min-w-0 items-center gap-0.5 overflow-x-auto rounded-full px-[3px] [scrollbar-width:none] [&::-webkit-scrollbar]:hidden ${
              tabScrollCue === 'init'
                ? 'max-sm:[mask-image:linear-gradient(to_right,#000_0%,#000_calc(100%-36px),transparent_100%)]'
                : ''
            }`}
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
                  className={`inline-flex h-[28px] shrink-0 cursor-pointer items-center justify-center rounded-full px-2.5 text-[11.5px] font-medium whitespace-nowrap transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[#1a73e8] sm:h-[30px] sm:text-xs dark:focus-visible:outline-[#60a5fa] ${
                    active
                      ? 'bg-[#1a73e8] text-white shadow-[0_2px_8px_-2px_rgba(26,115,232,0.58),inset_0_1px_0_rgba(255,255,255,0.22)]'
                      : 'text-slate-700 hover:bg-slate-900/[0.07] hover:text-slate-950 dark:text-[#c8d0e0] dark:hover:bg-white/[0.09] dark:hover:text-white'
                  }`}
                >
                  {item.tabLabel}
                </button>
              );
            })}
          </div>
        </div>

        <div className="flex w-full shrink-0 items-center justify-between gap-2 sm:w-auto sm:justify-end sm:gap-1.5">
          <span className="sp-tabular inline-flex h-[34px] shrink-0 items-center rounded-full border border-slate-900/12 bg-slate-900/[0.04] px-3 font-mono text-[11px] font-medium text-slate-700 sm:hidden dark:border-white/[0.14] dark:bg-white/[0.05] dark:text-[#c8d0e0]">
            {activeIndex + 1} / {items.length}
          </span>

          <div className="ml-auto flex shrink-0 items-center gap-1.5 sm:ml-0">
            <ThemeSplitPresetGroup
              copy={copy}
              splitPct={splitPct}
              onChangeSplitPct={setSplitPct}
              testIdPrefix="native"
            />

            <button
              type="button"
              data-testid="native-shot-zoom"
              aria-label={copy.zoomLabel}
              onClick={() => setLightboxOpen(true)}
              className={`${ICON_BTN_CLASS} h-[34px] w-[34px] shrink-0 backdrop-blur-md sm:h-[38px] sm:w-[38px]`}
            >
              <Maximize2 className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      <div className="relative">
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 -inset-y-2 -z-10 rounded-[26px] opacity-50 blur-2xl sm:-inset-x-3 dark:opacity-85"
          style={{ background: STAGE_AMBIENT_GLOW }}
        />

        <div
          id="sp-native-tabpanel"
          role="tabpanel"
          aria-labelledby={`sp-native-tab-${current.id}`}
          className="relative rounded-[16px] border border-slate-900/18 bg-[#0d121d] p-2 shadow-[0_24px_60px_-20px_rgba(15,23,42,0.34),0_10px_24px_-12px_rgba(15,23,42,0.2),inset_0_1px_0_rgba(255,255,255,0.16)] sm:rounded-[20px] sm:p-3 dark:border-white/[0.13] dark:shadow-[0_30px_76px_-22px_rgba(2,6,23,0.78),inset_0_1px_0_rgba(255,255,255,0.16)]"
          style={{ background: STAGE_BEZEL_SURFACE }}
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
        </div>
      </div>

      <div className="mt-2.5 flex w-full min-w-0 items-center justify-between gap-3 px-0.5 sm:mt-3">
        <p className="m-0 line-clamp-2 min-w-0 flex-1 text-xs leading-relaxed font-medium text-slate-600 sm:block sm:truncate sm:text-[13px] dark:text-[#c8d0e0]">
          {current.headline}
        </p>

        <div className="flex shrink-0 items-center gap-1.5">
          <button
            type="button"
            data-testid="native-prev-btn"
            onClick={stepPrev}
            aria-label={copy.prevLabel}
            className={`${ICON_BTN_CLASS} h-8 w-8`}
          >
            <ChevronLeft className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            data-testid="native-next-btn"
            onClick={stepNext}
            aria-label={copy.nextLabel}
            className={`${ICON_BTN_CLASS} h-8 w-8`}
          >
            <ChevronRight className="h-3.5 w-3.5" />
          </button>
        </div>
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
