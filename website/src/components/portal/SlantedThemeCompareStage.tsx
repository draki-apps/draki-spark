import { ChevronLeft, ChevronRight, Moon, Sun } from 'lucide-react';
import {
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  useRef,
  useState,
} from 'react';
import type {
  NativeScreenshotItem,
  NativeShowcaseCopy,
} from '../../data/screenshots';
import { withRuntimeBase } from '../../lib/urls';

export const SLANT_HALF_OFFSET = 6.5;

export interface SlantGeometry {
  p: number;
  topX: number;
  bottomX: number;
  clipPath: string;
}

/**
 * Tapers the diagonal horizontal offset near 0% and 100% so the divider remains a
 * single straight line segment whose midpoint at y=50% is always p%, while p=0 and
 * p=100 reveal 100% Dark or 100% Light with no leftover corner triangle.
 */
export function computeSlantGeometry(rawPct: number): SlantGeometry {
  const p = Math.min(100, Math.max(0, rawPct));
  const effS =
    SLANT_HALF_OFFSET *
    Math.min(1, p / SLANT_HALF_OFFSET, (100 - p) / SLANT_HALF_OFFSET);
  const topX = Number((p + effS).toFixed(3));
  const bottomX = Number((p - effS).toFixed(3));
  const clipPath = `polygon(0% 0%, ${topX}% 0%, ${bottomX}% 100%, 0% 100%)`;
  return { p, topX, bottomX, clipPath };
}

function resolveKeyStep(
  key: string,
  currentPct: number,
  shiftKey: boolean,
): number | null {
  const step = shiftKey ? 15 : 5;
  if (key === 'ArrowLeft' || key === 'ArrowDown') {
    return Math.max(0, currentPct - step);
  }
  if (key === 'ArrowRight' || key === 'ArrowUp') {
    return Math.min(100, currentPct + step);
  }
  if (key === 'Home') return 0;
  if (key === 'End') return 100;
  return null;
}

function resolvePresetMode(splitPct: number): 'light' | 'split' | 'dark' {
  const rounded = Math.round(splitPct);
  if (rounded >= 99) return 'light';
  if (rounded <= 1) return 'dark';
  return 'split';
}

interface SlantedThemeCompareStageProps {
  baseUrl: string;
  item: NativeScreenshotItem;
  copy: NativeShowcaseCopy;
  splitPct: number;
  onChangeSplitPct: (nextPct: number) => void;
  testIdPrefix?: string;
  variant?: 'stage' | 'lightbox';
}

export function SlantedThemeCompareStage({
  baseUrl,
  item,
  copy,
  splitPct,
  onChangeSplitPct,
  testIdPrefix = 'native',
  variant = 'stage',
}: SlantedThemeCompareStageProps) {
  const stageRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<HTMLDivElement>(null);
  const activePointerIdRef = useRef<number | null>(null);
  const [isDragging, setIsDragging] = useState(false);

  const { p, topX, bottomX, clipPath } = computeSlantGeometry(splitPct);
  const roundedPct = Math.round(p);

  const updateFromClientX = (clientX: number) => {
    const el = stageRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    const next = Math.min(
      100,
      Math.max(0, ((clientX - rect.left) / rect.width) * 100),
    );
    onChangeSplitPct(next);
  };

  const handlePointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    e.preventDefault();
    activePointerIdRef.current = e.pointerId;
    setIsDragging(true);
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // Synthetic PointerEvents lack an active OS pointer entry in Chromium.
    }
    updateFromClientX(e.clientX);
    handleRef.current?.focus({ preventScroll: true });
  };

  const handlePointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (activePointerIdRef.current !== e.pointerId) return;
    e.preventDefault();
    updateFromClientX(e.clientX);
  };

  const endPointerDrag = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (activePointerIdRef.current !== e.pointerId) return;
    try {
      if (e.currentTarget.hasPointerCapture(e.pointerId)) {
        e.currentTarget.releasePointerCapture(e.pointerId);
      }
    } catch {
      // Synthetic PointerEvents do not hold capture state.
    }
    activePointerIdRef.current = null;
    setIsDragging(false);
  };

  const handleSliderKeyDown = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    const nextPct = resolveKeyStep(e.key, p, e.shiftKey);
    if (nextPct === null) return;
    e.preventDefault();
    e.stopPropagation();
    onChangeSplitPct(nextPct);
  };

  const showLightBadge = topX >= 18;
  const showDarkBadge = topX <= 82;
  const showDividerLine = p > 0.4 && p < 99.6;

  const sizeClass =
    variant === 'lightbox' ? 'w-full max-w-[820px]' : 'w-full max-w-[720px]';

  return (
    <div
      ref={stageRef}
      data-testid={`${testIdPrefix}-compare-stage`}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={endPointerDrag}
      onPointerCancel={endPointerDrag}
      onLostPointerCapture={endPointerDrag}
      className={`group relative ${sizeClass} aspect-[780/540] cursor-ew-resize touch-none select-none`}
    >
      <div className="relative h-full w-full overflow-hidden rounded-[13px] border border-white/18 bg-[#0c0f17] shadow-[0_28px_72px_-20px_rgba(2,6,23,0.75)] sm:rounded-[16px]">
        <picture className="pointer-events-none block h-full w-full select-none">
          <source
            srcSet={withRuntimeBase(baseUrl, item.darkWebp)}
            type="image/webp"
          />
          <img
            data-testid={`${testIdPrefix}-dark-img`}
            src={withRuntimeBase(baseUrl, item.darkPng)}
            alt={item.altDark}
            width={item.width}
            height={item.height}
            draggable={false}
            loading="eager"
            decoding="sync"
            className="pointer-events-none block h-full w-full object-cover select-none"
          />
        </picture>

        <div
          data-testid={`${testIdPrefix}-light-overlay`}
          className="pointer-events-none absolute inset-0 select-none"
          style={{
            clipPath,
            WebkitClipPath: clipPath,
          }}
        >
          <picture className="block h-full w-full">
            <source
              srcSet={withRuntimeBase(baseUrl, item.lightWebp)}
              type="image/webp"
            />
            <img
              data-testid={`${testIdPrefix}-light-img`}
              src={withRuntimeBase(baseUrl, item.lightPng)}
              alt={item.altLight}
              width={item.width}
              height={item.height}
              draggable={false}
              loading="eager"
              decoding="sync"
              className="pointer-events-none block h-full w-full object-cover select-none"
            />
          </picture>
        </div>

        <svg
          aria-hidden="true"
          data-testid={`${testIdPrefix}-divider-svg`}
          className={`pointer-events-none absolute inset-0 h-full w-full transition-opacity duration-150 ${
            showDividerLine ? 'opacity-100' : 'opacity-0'
          }`}
        >
          <line
            x1={`${topX}%`}
            y1="0%"
            x2={`${bottomX}%`}
            y2="100%"
            stroke="rgba(15, 23, 42, 0.52)"
            strokeWidth="4.5"
          />
          <line
            x1={`${topX}%`}
            y1="0%"
            x2={`${bottomX}%`}
            y2="100%"
            stroke="rgba(96, 165, 250, 0.72)"
            strokeWidth="2.5"
          />
          <line
            data-testid={`${testIdPrefix}-divider-line`}
            x1={`${topX}%`}
            y1="0%"
            x2={`${bottomX}%`}
            y2="100%"
            stroke="rgba(255, 255, 255, 0.98)"
            strokeWidth="1.5"
          />
        </svg>
      </div>

      <span
        data-testid={`${testIdPrefix}-badge-light`}
        aria-hidden="true"
        className={`pointer-events-none absolute -top-3.5 left-2.5 z-10 inline-flex items-center gap-1 rounded-full border border-slate-900/15 bg-white/95 px-2 py-0.5 font-mono text-[9.5px] leading-3.5 font-semibold text-slate-800 shadow-[0_6px_16px_rgba(15,23,42,0.22)] backdrop-blur-md transition-all duration-150 sm:-top-3 sm:left-3 sm:px-2.5 sm:text-[10.5px] sm:leading-4 ${
          showLightBadge
            ? 'translate-y-0 opacity-100'
            : '-translate-y-1 opacity-0'
        }`}
      >
        <Sun className="h-2.5 w-2.5 text-amber-500" />
        <span>{copy.lightLabel}</span>
      </span>

      <span
        data-testid={`${testIdPrefix}-badge-dark`}
        aria-hidden="true"
        className={`pointer-events-none absolute -top-3.5 right-2.5 z-10 inline-flex items-center gap-1 rounded-full border border-white/20 bg-[#0d121d]/94 px-2 py-0.5 font-mono text-[9.5px] leading-3.5 font-semibold text-[#eef2ff] shadow-[0_6px_16px_rgba(0,0,0,0.45)] backdrop-blur-md transition-all duration-150 sm:-top-3 sm:right-3 sm:px-2.5 sm:text-[10.5px] sm:leading-4 ${
          showDarkBadge
            ? 'translate-y-0 opacity-100'
            : '-translate-y-1 opacity-0'
        }`}
      >
        <Moon className="h-2.5 w-2.5 text-[#60a5fa]" />
        <span>{copy.darkLabel}</span>
      </span>

      <div
        ref={handleRef}
        role="slider"
        tabIndex={0}
        aria-label={copy.sliderAriaLabel}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={roundedPct}
        aria-valuetext={`${roundedPct}% ${copy.lightLabel} / ${100 - roundedPct}% ${copy.darkLabel}`}
        data-testid={`${testIdPrefix}-slider-handle`}
        onKeyDown={handleSliderKeyDown}
        style={{ left: `${p}%`, top: '50%' }}
        className="absolute z-20 flex h-11 w-11 -translate-x-1/2 -translate-y-1/2 cursor-ew-resize touch-none items-center justify-center rounded-full select-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#38bdf8]"
      >
        <span
          className={`flex h-10 w-10 items-center justify-center gap-1 rounded-full border-2 border-white/95 bg-[#0f172a]/92 text-white shadow-[0_10px_26px_rgba(0,0,0,0.5),0_0_0_1px_rgba(15,23,42,0.4)] backdrop-blur-md transition-transform duration-150 ${
            isDragging
              ? 'scale-108 ring-4 ring-[#38bdf8]/40'
              : 'group-hover:scale-105'
          }`}
        >
          <ChevronLeft className="h-3.5 w-3.5 stroke-[2.4] text-amber-300" />
          <ChevronRight className="h-3.5 w-3.5 stroke-[2.4] text-[#7dd3fc]" />
        </span>
      </div>
    </div>
  );
}

interface ThemeSplitPresetGroupProps {
  copy: NativeShowcaseCopy;
  splitPct: number;
  onChangeSplitPct: (nextPct: number) => void;
  testIdPrefix?: string;
  darkChrome?: boolean;
}

export function ThemeSplitPresetGroup({
  copy,
  splitPct,
  onChangeSplitPct,
  testIdPrefix = 'native',
  darkChrome = false,
}: ThemeSplitPresetGroupProps) {
  const activeMode = resolvePresetMode(splitPct);

  const containerClass = darkChrome
    ? 'm-0 inline-flex min-w-0 items-center rounded-xl border border-white/14 bg-white/[0.05] p-0.5'
    : 'sp-inset m-0 inline-flex min-w-0 items-center rounded-xl p-0.5';

  const inactiveClass = darkChrome
    ? 'text-[#b6bfd3] hover:text-white'
    : 'sp-secondary hover:opacity-100';

  return (
    <fieldset className={containerClass} aria-label={copy.themeGroupLabel}>
      <button
        type="button"
        data-testid={`${testIdPrefix}-preset-light`}
        aria-pressed={activeMode === 'light'}
        onClick={() => onChangeSplitPct(100)}
        className={`inline-flex cursor-pointer items-center gap-1 rounded-lg px-2.5 py-1 font-mono text-[11px] font-medium transition-colors ${
          activeMode === 'light'
            ? 'bg-[#1a73e8] text-white shadow-xs'
            : inactiveClass
        }`}
      >
        <Sun className="h-3 w-3" />
        <span>{copy.lightLabel}</span>
      </button>

      <button
        type="button"
        data-testid={`${testIdPrefix}-preset-split`}
        aria-pressed={activeMode === 'split'}
        onClick={() => onChangeSplitPct(50)}
        className={`inline-flex cursor-pointer items-center gap-1 rounded-lg px-2.5 py-1 font-mono text-[11px] font-medium transition-colors ${
          activeMode === 'split'
            ? 'bg-[#1a73e8] text-white shadow-xs'
            : inactiveClass
        }`}
      >
        <svg
          aria-hidden="true"
          viewBox="0 0 12 12"
          className="h-3 w-3 shrink-0"
          fill="none"
        >
          <rect
            x="1"
            y="1.5"
            width="10"
            height="9"
            rx="2"
            stroke="currentColor"
            strokeWidth="1.25"
          />
          <line
            x1="7.4"
            y1="1.8"
            x2="4.6"
            y2="10.2"
            stroke="currentColor"
            strokeWidth="1.35"
            strokeLinecap="round"
          />
        </svg>
        <span>{copy.splitLabel}</span>
      </button>

      <button
        type="button"
        data-testid={`${testIdPrefix}-preset-dark`}
        aria-pressed={activeMode === 'dark'}
        onClick={() => onChangeSplitPct(0)}
        className={`inline-flex cursor-pointer items-center gap-1 rounded-lg px-2.5 py-1 font-mono text-[11px] font-medium transition-colors ${
          activeMode === 'dark'
            ? 'bg-[#1a73e8] text-white shadow-xs'
            : inactiveClass
        }`}
      >
        <Moon className="h-3 w-3" />
        <span>{copy.darkLabel}</span>
      </button>
    </fieldset>
  );
}
