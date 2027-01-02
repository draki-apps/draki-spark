import { ChevronLeft, ChevronRight } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import {
  NATIVE_SCREENSHOTS,
  NATIVE_SHOWCASE_COPY,
} from '../../data/screenshots';
import {
  NATIVE_SCREENSHOTS_ZH,
  NATIVE_SHOWCASE_COPY_ZH,
} from '../../data/screenshots-zh';
import { withRuntimeBase } from '../../lib/urls';
import { SlantedThemeCompareStage } from './SlantedThemeCompareStage';

const STAGE_AMBIENT_GLOW =
  'radial-gradient(50% 56% at 22% 24%, rgba(56, 189, 248, 0.2), transparent 72%), radial-gradient(50% 56% at 78% 78%, rgba(37, 99, 235, 0.22), transparent 72%)';

const STAGE_BEZEL_SURFACE =
  'radial-gradient(56% 62% at 20% 22%, rgba(125, 211, 252, 0.14), transparent 70%), radial-gradient(54% 60% at 82% 78%, rgba(37, 99, 235, 0.16), transparent 72%), linear-gradient(155deg, #161e2e 0%, #0e1421 54%, #0a0e17 100%)';

const NAV_ARROW_CLASS =
  'inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-full border border-slate-900/12 bg-slate-900/[0.03] text-slate-600 transition-colors hover:border-slate-900/24 hover:bg-slate-900/[0.07] hover:text-slate-950 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1a73e8] sm:h-8 sm:w-8 dark:border-white/[0.12] dark:bg-white/[0.04] dark:text-[#aeb8cc] dark:hover:border-white/[0.24] dark:hover:bg-white/[0.09] dark:hover:text-white dark:focus-visible:outline-[#60a5fa]';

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
  const rootRef = useRef<HTMLElement>(null);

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
      if (!rootRef.current?.contains(document.activeElement)) return;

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
  }, [items.length]);

  const current = items[activeIndex] ?? items[0];
  const stepPrev = () =>
    setActiveIndex(prev => (prev - 1 + items.length) % items.length);
  const stepNext = () => setActiveIndex(prev => (prev + 1) % items.length);

  return (
    <figure
      ref={rootRef}
      aria-label={copy.showcaseHeading}
      data-testid="native-desktop-showcase"
      className="not-content m-0 mx-auto w-full max-w-[980px] min-w-0"
    >
      <div className="relative">
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-x-0 -inset-y-2 -z-10 rounded-[26px] opacity-50 blur-2xl sm:-inset-x-3 dark:opacity-85"
          style={{ background: STAGE_AMBIENT_GLOW }}
        />

        <div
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
          />
        </div>
      </div>

      <figcaption className="mt-2.5 flex w-full min-w-0 items-center justify-between gap-2.5 px-1 sm:mt-3">
        <div className="flex min-w-0 flex-1 items-center gap-2 text-xs leading-snug sm:text-[13px]">
          <span
            data-testid="native-slide-counter"
            className="sp-tabular shrink-0 font-mono text-[11px] font-medium text-slate-500 dark:text-[#8f98ae]"
          >
            {activeIndex + 1} / {items.length}
          </span>
          <span
            aria-hidden="true"
            className="shrink-0 text-slate-400 select-none dark:text-white/25"
          >
            ·
          </span>
          <p className="m-0 min-w-0 truncate text-slate-600 dark:text-[#c4cde0]">
            <span className="hidden font-medium text-slate-800 sm:inline dark:text-[#e5eaf5]">
              {current.tabLabel}
            </span>
            <span
              aria-hidden="true"
              className="hidden text-slate-400 sm:inline dark:text-white/30"
            >
              {' — '}
            </span>
            <span>{current.headline}</span>
          </p>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            data-testid="native-prev-btn"
            onClick={stepPrev}
            aria-label={copy.prevLabel}
            className={NAV_ARROW_CLASS}
          >
            <ChevronLeft className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            data-testid="native-next-btn"
            onClick={stepNext}
            aria-label={copy.nextLabel}
            className={NAV_ARROW_CLASS}
          >
            <ChevronRight className="h-3.5 w-3.5" />
          </button>
        </div>
      </figcaption>
    </figure>
  );
}
