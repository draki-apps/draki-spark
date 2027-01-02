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

  const showDividerLine = p > 0.4 && p < 99.6;
  const sizeClass =
    variant === 'lightbox' ? 'w-full max-w-[960px]' : 'w-full max-w-[980px]';
  const frameShadowClass =
    variant === 'lightbox'
      ? 'shadow-[0_32px_80px_-20px_rgba(2,6,23,0.88)]'
      : 'shadow-[0_16px_42px_-16px_rgba(2,6,23,0.74)]';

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
      <div
        className={`relative h-full w-full overflow-hidden rounded-[10px] bg-[#0b0f18] ring-1 ring-white/[0.15] sm:rounded-[13px] ${frameShadowClass}`}
      >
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
            stroke="rgba(2, 6, 23, 0.44)"
            strokeWidth="3"
          />
          <line
            data-testid={`${testIdPrefix}-divider-line`}
            x1={`${topX}%`}
            y1="0%"
            x2={`${bottomX}%`}
            y2="100%"
            stroke="rgba(255, 255, 255, 0.94)"
            strokeWidth="1.35"
          />
        </svg>
      </div>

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
        className="absolute z-20 flex h-11 w-11 -translate-x-1/2 -translate-y-1/2 cursor-ew-resize touch-none items-center justify-center rounded-full select-none focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-[#1a73e8] dark:focus-visible:outline-[#60a5fa]"
      >
        <span
          data-testid={`${testIdPrefix}-slider-knob`}
          className={`flex h-[26px] w-[26px] items-center justify-center -space-x-0.5 rounded-full border-[1.5px] bg-[#0b101b]/92 shadow-[0_8px_20px_rgba(2,6,23,0.6),0_0_0_1px_rgba(2,6,23,0.36),inset_0_1px_0_rgba(255,255,255,0.26)] backdrop-blur-md transition-transform duration-150 sm:h-[34px] sm:w-[34px] sm:space-x-0 ${
            isDragging
              ? 'scale-108 border-[#93c5fd] text-white ring-3 ring-[#60a5fa]/35'
              : 'border-white/90 text-[#f1f5f9] group-hover:scale-105 group-hover:border-white group-hover:text-white'
          }`}
        >
          <ChevronLeft className="h-2.5 w-2.5 stroke-[2.2] text-current sm:h-3 sm:w-3" />
          <ChevronRight className="h-2.5 w-2.5 stroke-[2.2] text-current sm:h-3 sm:w-3" />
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
    ? 'm-0 inline-flex h-[36px] min-w-0 shrink-0 items-center gap-0.5 rounded-full border border-white/[0.14] bg-white/[0.05] p-[3px]'
    : 'm-0 inline-flex h-[34px] min-w-0 shrink-0 items-center gap-0.5 rounded-full border border-slate-900/12 bg-slate-900/[0.04] p-[3px] backdrop-blur-md sm:h-[38px] dark:border-white/[0.14] dark:bg-white/[0.05]';

  const inactiveClass = darkChrome
    ? 'text-[#c8d0e0] hover:bg-white/[0.09] hover:text-white'
    : 'text-slate-700 hover:bg-slate-900/[0.07] hover:text-slate-950 dark:text-[#c8d0e0] dark:hover:bg-white/[0.09] dark:hover:text-white';

  const buttonBaseClass = darkChrome
    ? 'inline-flex h-[28px] cursor-pointer items-center justify-center gap-1 rounded-full px-2 text-[11.5px] font-medium whitespace-nowrap transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[#60a5fa] sm:px-2.5'
    : 'inline-flex h-[26px] cursor-pointer items-center justify-center gap-1 rounded-full px-2 text-[11.5px] font-medium whitespace-nowrap transition-colors focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-[#1a73e8] sm:h-[30px] sm:px-2.5 sm:text-xs dark:focus-visible:outline-[#60a5fa]';

  const activeClass =
    'bg-[#1a73e8] text-white shadow-[0_2px_8px_-2px_rgba(26,115,232,0.58),inset_0_1px_0_rgba(255,255,255,0.22)]';

  const labelSpanClass = darkChrome
    ? 'sr-only sm:not-sr-only'
    : 'max-[359px]:sr-only';

  return (
    <fieldset className={containerClass} aria-label={copy.themeGroupLabel}>
      <button
        type="button"
        data-testid={`${testIdPrefix}-preset-light`}
        aria-pressed={activeMode === 'light'}
        onClick={() => onChangeSplitPct(100)}
        className={`${buttonBaseClass} ${
          activeMode === 'light' ? activeClass : inactiveClass
        }`}
      >
        <Sun className="h-3 w-3 shrink-0" />
        <span className={labelSpanClass}>{copy.lightLabel}</span>
      </button>

      <button
        type="button"
        data-testid={`${testIdPrefix}-preset-split`}
        aria-pressed={activeMode === 'split'}
        onClick={() => onChangeSplitPct(50)}
        className={`${buttonBaseClass} ${
          activeMode === 'split' ? activeClass : inactiveClass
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
        <span className={labelSpanClass}>{copy.splitLabel}</span>
      </button>

      <button
        type="button"
        data-testid={`${testIdPrefix}-preset-dark`}
        aria-pressed={activeMode === 'dark'}
        onClick={() => onChangeSplitPct(0)}
        className={`${buttonBaseClass} ${
          activeMode === 'dark' ? activeClass : inactiveClass
        }`}
      >
        <Moon className="h-3 w-3 shrink-0" />
        <span className={labelSpanClass}>{copy.darkLabel}</span>
      </button>
    </fieldset>
  );
}
