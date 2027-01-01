import { animate, createScope, spring } from 'animejs';
import { useEffect, useRef, useState } from 'react';
import { WORKFLOW_DECK } from '../../data/site';

export default function FannedWorkflowShowcase() {
  const [activeIndex, setActiveIndex] = useState(1);
  const [dealt, setDealt] = useState(false);
  const [isDesktop, setIsDesktop] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const cardRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const scopeRef = useRef<ReturnType<typeof createScope> | null>(null);

  useEffect(() => {
    const mq = window.matchMedia('(min-width: 1024px)');
    const sync = () => setIsDesktop(mq.matches);
    sync();
    mq.addEventListener('change', sync);
    return () => mq.removeEventListener('change', sync);
  }, []);

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;

    const reduced = window.matchMedia(
      '(prefers-reduced-motion: reduce)',
    ).matches;
    if (reduced) {
      setDealt(true);
      return;
    }

    scopeRef.current = createScope({ root });

    const observer = new IntersectionObserver(
      entries => {
        if (entries.some(entry => entry.isIntersecting)) {
          setDealt(true);
          observer.disconnect();
        }
      },
      { threshold: 0.2 },
    );
    observer.observe(root);

    return () => {
      observer.disconnect();
      scopeRef.current?.revert();
      scopeRef.current = null;
    };
  }, []);

  useEffect(() => {
    if (!dealt) return;
    const reduced = window.matchMedia(
      '(prefers-reduced-motion: reduce)',
    ).matches;

    if (!isDesktop) {
      cardRefs.current.forEach(el => {
        if (el) el.style.transform = '';
      });
      return;
    }

    const desktopSpread = 235;
    const poses = [
      { x: -desktopSpread, y: 18, rotate: -6 },
      { x: 0, y: 0, rotate: 0 },
      { x: desktopSpread, y: 18, rotate: 6 },
    ];

    const run = () => {
      cardRefs.current.forEach((el, idx) => {
        if (!el) return;
        const base = poses[idx];
        const isFront = idx === activeIndex;
        const targetX = base.x;
        const targetY = isFront ? -14 : base.y + 12;
        const targetRotate = isFront ? 0 : base.rotate;
        const targetScale = isFront ? 1.035 : 0.96;

        if (reduced) {
          el.style.transform = `translate3d(${targetX}px, ${targetY}px, 0) rotate(${targetRotate}deg) scale(${targetScale})`;
          return;
        }

        animate(el, {
          translateX: targetX,
          translateY: targetY,
          rotate: targetRotate,
          scale: targetScale,
          ease: spring({ stiffness: 260, damping: 24 }),
        });
      });
    };

    if (scopeRef.current) {
      scopeRef.current.add(run);
    } else {
      run();
    }
  }, [activeIndex, dealt, isDesktop]);

  return (
    <div ref={rootRef} className="relative">
      <div className="grid gap-4 lg:relative lg:block lg:h-[390px]">
        {WORKFLOW_DECK.map((card, idx) => {
          const isFront = idx === activeIndex;
          return (
            <button
              key={card.id}
              ref={el => {
                cardRefs.current[idx] = el;
              }}
              type="button"
              aria-pressed={isFront}
              onClick={() => setActiveIndex(idx)}
              onMouseEnter={() => setActiveIndex(idx)}
              style={{
                zIndex: isFront ? 30 : 20 - Math.abs(idx - activeIndex),
              }}
              className={`w-full cursor-pointer rounded-2xl border p-6 text-left shadow-[0_28px_68px_-28px_rgba(0,0,0,0.9)] transition-colors duration-200 focus-visible:outline-2 focus-visible:outline-[#2b8cff] lg:absolute lg:top-8 lg:left-1/2 lg:-ml-[220px] lg:w-[440px] ${
                isFront
                  ? 'border-white/[0.18] bg-[#141824]'
                  : 'border-white/[0.09] bg-[#10131c]/95 hover:border-white/[0.14]'
              }`}
            >
              <div className="flex items-center justify-between gap-2">
                <span
                  className="font-mono text-[11px] font-semibold tracking-[0.08em]"
                  style={{ color: card.accent }}
                >
                  {card.eyebrow}
                </span>
                <span className="rounded-md border border-white/[0.08] bg-white/[0.04] px-2 py-0.5 font-mono text-[10px] text-[#98a1b6]">
                  {card.rows.length} triggers
                </span>
              </div>

              <h3 className="mt-2.5 text-lg font-semibold tracking-[-0.02em] text-[#f5f7fc]">
                {card.title}
              </h3>

              <div className="mt-5 space-y-2">
                {card.rows.map(row => (
                  <div
                    key={row.trigger}
                    className="flex items-center justify-between gap-3 rounded-xl border border-white/[0.06] bg-[#0b0e15] px-3 py-2.5"
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <span
                        className="shrink-0 rounded-md px-2 py-0.5 font-mono text-[11px] font-semibold"
                        style={{
                          backgroundColor: `${card.accent}22`,
                          color: card.accent,
                        }}
                      >
                        {row.trigger}
                      </span>
                      <span className="truncate text-xs text-[#dce2f0]">
                        {row.title}
                      </span>
                    </div>
                    <span className="shrink-0 font-mono text-[10.5px] text-[#7f889e]">
                      {row.meta}
                    </span>
                  </div>
                ))}
              </div>
            </button>
          );
        })}
      </div>
    </div>
  );
}
