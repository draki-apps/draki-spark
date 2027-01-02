import { animate, createScope, type JSAnimation, spring } from 'animejs';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { WORKFLOW_DECK } from '../../data/site';
import { WORKFLOW_DECK_ZH } from '../../data/site-zh';

interface CardPose {
  x: number;
  y: number;
  rotate: number;
  scale: number;
}

const DESKTOP_SLOTS = [
  { x: -250, y: 16, rotate: -6 },
  { x: 0, y: 0, rotate: 0 },
  { x: 250, y: 16, rotate: 6 },
] as const;

// Static SSR classes render the desktop fan immediately before hydration so cards never stack at x=0.
const SSR_DESKTOP_TRANSFORMS = [
  'lg:[transform:translate3d(-250px,26px,0)_rotate(-6deg)_scale(0.96)]',
  'lg:[transform:translate3d(0px,-12px,0)_rotate(0deg)_scale(1.035)]',
  'lg:[transform:translate3d(250px,26px,0)_rotate(6deg)_scale(0.96)]',
] as const;

const DOCK_LABELS: Record<string, { en: string; zh: string }> = {
  'notes-ai': { en: 'Notes & AI', zh: '笔记与 AI' },
  dev: { en: 'Color & Auth', zh: '色彩与安全' },
  ops: { en: 'Files & Ops', zh: '文件与运维' },
};

function computeDesktopPose(
  idx: number,
  activeIndex: number,
  hoveredIndex: number | null,
): CardPose {
  const slot = DESKTOP_SLOTS[idx] ?? DESKTOP_SLOTS[1];
  const isFront = idx === activeIndex;
  const isHovered = !isFront && hoveredIndex === idx;

  if (isFront) {
    return { x: slot.x, y: -12, rotate: 0, scale: 1.035 };
  }
  if (isHovered) {
    return {
      x: slot.x,
      y: slot.y + 2,
      rotate: slot.rotate * 0.75,
      scale: 0.985,
    };
  }
  return { x: slot.x, y: slot.y + 10, rotate: slot.rotate, scale: 0.96 };
}

function writeTransform(el: HTMLElement, pose: CardPose) {
  el.style.transform = `translate3d(${pose.x}px, ${pose.y}px, 0) rotate(${pose.rotate}deg) scale(${pose.scale})`;
}

export default function FannedWorkflowShowcase({
  locale = 'en',
}: {
  locale?: 'en' | 'zh';
}) {
  const zh = locale === 'zh';
  const deck = zh ? WORKFLOW_DECK_ZH : WORKFLOW_DECK;
  const [activeIndex, setActiveIndex] = useState(1);
  const [hoveredIndex, setHoveredIndex] = useState<number | null>(null);
  const [isDesktop, setIsDesktop] = useState(
    () =>
      typeof window !== 'undefined' &&
      window.matchMedia('(min-width: 1024px)').matches,
  );

  const rootRef = useRef<HTMLDivElement>(null);
  const cardRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const scopeRef = useRef<ReturnType<typeof createScope> | null>(null);
  const animsRef = useRef<JSAnimation[]>([]);
  const didMountSettleRef = useRef(false);
  const posesRef = useRef<CardPose[]>(
    DESKTOP_SLOTS.map((_, idx) => computeDesktopPose(idx, 1, null)),
  );

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;

    scopeRef.current = createScope({ root });
    const mq = window.matchMedia('(min-width: 1024px)');
    const syncViewport = () => setIsDesktop(mq.matches);
    syncViewport();
    mq.addEventListener('change', syncViewport);

    return () => {
      mq.removeEventListener('change', syncViewport);
      for (const anim of animsRef.current) anim.cancel();
      animsRef.current = [];
      scopeRef.current?.revert();
      scopeRef.current = null;
    };
  }, []);

  useEffect(() => {
    for (const anim of animsRef.current) anim.cancel();
    animsRef.current = [];

    if (!isDesktop) {
      for (const el of cardRefs.current) {
        if (el) el.style.transform = '';
      }
      return;
    }

    const reduced = window.matchMedia(
      '(prefers-reduced-motion: reduce)',
    ).matches;
    const isFirstSettle = !didMountSettleRef.current;
    didMountSettleRef.current = true;

    const runSpring = () => {
      cardRefs.current.forEach((el, idx) => {
        if (!el) return;
        const target = computeDesktopPose(idx, activeIndex, hoveredIndex);
        const current = posesRef.current[idx];

        if (reduced) {
          Object.assign(current, target);
          writeTransform(el, current);
          return;
        }

        if (isFirstSettle) {
          current.x = target.x * 0.88;
          current.y = target.y + 8;
          writeTransform(el, current);
        }

        writeTransform(el, current);
        animsRef.current.push(
          animate(current, {
            x: target.x,
            y: target.y,
            rotate: target.rotate,
            scale: target.scale,
            ease: spring({ stiffness: 280, damping: 24 }),
            onUpdate: () => writeTransform(el, current),
          }),
        );
      });
    };

    if (scopeRef.current) {
      scopeRef.current.add(runSpring);
    } else {
      runSpring();
    }
  }, [activeIndex, hoveredIndex, isDesktop]);

  const stepCard = (delta: -1 | 1) => {
    setHoveredIndex(null);
    setActiveIndex(prev => (prev + delta + deck.length) % deck.length);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      stepCard(-1);
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      stepCard(1);
    }
  };

  return (
    <div ref={rootRef} className="relative w-full min-w-0 max-w-full">
      <div className="mx-auto grid w-full min-w-0 max-w-xl grid-cols-[minmax(0,1fr)] lg:relative lg:block lg:h-[358px] lg:max-w-none">
        {deck.map((card, idx) => {
          const isFront = idx === activeIndex;
          const ssrTransform =
            SSR_DESKTOP_TRANSFORMS[idx] ?? SSR_DESKTOP_TRANSFORMS[1];

          return (
            <button
              key={card.id}
              ref={el => {
                cardRefs.current[idx] = el;
              }}
              type="button"
              aria-pressed={isFront}
              onKeyDown={handleKeyDown}
              onClick={() => setActiveIndex(idx)}
              onMouseEnter={() => setHoveredIndex(idx)}
              onMouseLeave={() =>
                setHoveredIndex(prev => (prev === idx ? null : prev))
              }
              style={{
                zIndex: isFront ? 30 : 20 - Math.abs(idx - activeIndex),
              }}
              // Exclude transform from CSS transition so CSS never fights Anime.js spring physics.
              className={`${
                isFront ? 'block' : 'hidden lg:block'
              } ${ssrTransform} w-full min-w-0 max-w-full cursor-pointer overflow-hidden rounded-2xl border bg-white p-4 text-left transition-[border-color,box-shadow,background-color] duration-200 focus-visible:outline-2 focus-visible:outline-[#1a73e8] sm:p-6 lg:absolute lg:top-5 lg:left-1/2 lg:-ml-[228px] lg:w-[456px] dark:bg-[#12151f] ${
                isFront
                  ? 'border-[#1a73e8]/50 shadow-[0_26px_58px_-18px_rgba(15,23,42,0.22),0_0_32px_-16px_rgba(26,115,232,0.22),inset_0_1px_0_rgba(255,255,255,1)] dark:border-[#2b8cff]/55 dark:shadow-[0_36px_80px_-18px_rgba(0,0,0,0.94),0_0_48px_-18px_rgba(43,140,255,0.34),inset_0_1px_0_rgba(255,255,255,0.12)]'
                  : 'border-slate-900/12 shadow-[0_18px_42px_-20px_rgba(15,23,42,0.14),inset_0_1px_0_rgba(255,255,255,0.95)] hover:border-slate-900/24 dark:border-white/[0.11] dark:shadow-[0_26px_56px_-20px_rgba(0,0,0,0.88),inset_0_1px_0_rgba(255,255,255,0.07)] dark:hover:border-white/[0.22]'
              }`}
            >
              <div className="flex min-w-0 items-center gap-2.5">
                <span
                  className="h-2.5 w-2.5 shrink-0 rounded-full"
                  style={{
                    backgroundColor: card.accent,
                    boxShadow: `0 0 12px ${card.accent}66`,
                  }}
                  aria-hidden="true"
                />
                <h3 className="sp-heading min-w-0 text-[1.02rem] leading-snug font-semibold tracking-[-0.02em] sm:text-lg">
                  {card.title}
                </h3>
              </div>

              <div className="mt-3.5 grid min-w-0 grid-cols-[minmax(0,1fr)] gap-2 sm:mt-4">
                {card.rows.map(row => (
                  <div
                    key={row.trigger}
                    className="sp-inset flex min-w-0 items-center justify-between gap-2 rounded-xl px-2.5 py-2 sm:px-3 sm:py-2.5"
                  >
                    <div className="flex min-w-0 flex-1 items-center gap-2">
                      <span
                        className="shrink-0 rounded-md px-2 py-0.5 font-mono text-[11px] font-semibold"
                        style={{
                          backgroundColor: `${card.accent}20`,
                          color: card.accent,
                        }}
                      >
                        {row.trigger}
                      </span>
                      <span className="sp-secondary min-w-0 truncate text-xs font-medium">
                        {row.title}
                      </span>
                    </div>
                    <span className="sp-dim sp-tabular shrink-0 font-mono text-[10.5px]">
                      {row.meta}
                    </span>
                  </div>
                ))}
              </div>
            </button>
          );
        })}
      </div>

      <div className="mt-5 flex min-w-0 items-center justify-center gap-2.5 lg:mt-3">
        <button
          type="button"
          onClick={() => stepCard(-1)}
          aria-label={zh ? '上一组工作流' : 'Previous workflow card'}
          className="hidden h-8 w-8 shrink-0 cursor-pointer items-center justify-center rounded-full border border-slate-900/12 bg-white text-slate-700 transition-colors hover:border-slate-900/25 hover:text-slate-950 focus-visible:outline-2 focus-visible:outline-[#1a73e8] sm:inline-flex dark:border-white/[0.11] dark:bg-[#12151f] dark:text-[#9ea4b8] dark:hover:border-white/[0.24] dark:hover:text-white"
        >
          <ChevronLeft className="h-4 w-4" />
        </button>

        <div className="inline-flex max-w-full min-w-0 items-center gap-1 rounded-full border border-slate-900/12 bg-white p-1 shadow-sm dark:border-white/[0.1] dark:bg-[#12151f]">
          {deck.map((card, idx) => {
            const active = idx === activeIndex;
            const pillLabel = DOCK_LABELS[card.id]?.[locale] ?? card.eyebrow;

            return (
              <button
                key={card.id}
                type="button"
                aria-pressed={active}
                onKeyDown={handleKeyDown}
                onClick={() => {
                  setHoveredIndex(null);
                  setActiveIndex(idx);
                }}
                className={`inline-flex min-w-0 cursor-pointer items-center gap-1.5 rounded-full px-2.5 py-1.5 text-[11.5px] font-medium transition-colors focus-visible:outline-2 focus-visible:outline-[#1a73e8] sm:px-3.5 sm:text-xs ${
                  active
                    ? 'bg-[#1a73e8]/14 text-[#0b57d0] shadow-[inset_0_0_0_1px_rgba(26,115,232,0.38)] dark:bg-[#2b8cff]/22 dark:text-[#f0f6ff] dark:shadow-[inset_0_0_0_1px_rgba(96,165,250,0.45)]'
                    : 'text-slate-700 hover:bg-slate-900/[0.04] hover:text-slate-950 dark:text-[#9ea4b8] dark:hover:bg-white/[0.05] dark:hover:text-white'
                }`}
              >
                <span
                  className={`h-1.5 shrink-0 rounded-full transition-[width,background-color] duration-200 ${
                    active ? 'w-3' : 'w-1.5 opacity-70'
                  }`}
                  style={{ backgroundColor: card.accent }}
                  aria-hidden="true"
                />
                <span className="truncate">{pillLabel}</span>
              </button>
            );
          })}
        </div>

        <button
          type="button"
          onClick={() => stepCard(1)}
          aria-label={zh ? '下一组工作流' : 'Next workflow card'}
          className="hidden h-8 w-8 shrink-0 cursor-pointer items-center justify-center rounded-full border border-slate-900/12 bg-white text-slate-700 transition-colors hover:border-slate-900/25 hover:text-slate-950 focus-visible:outline-2 focus-visible:outline-[#1a73e8] sm:inline-flex dark:border-white/[0.11] dark:bg-[#12151f] dark:text-[#9ea4b8] dark:hover:border-white/[0.24] dark:hover:text-white"
        >
          <ChevronRight className="h-4 w-4" />
        </button>
      </div>
    </div>
  );
}
