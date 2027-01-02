import { animate, createScope, spring } from 'animejs';
import { useEffect, useRef, useState } from 'react';
import { WORKFLOW_DECK } from '../../data/site';
import { WORKFLOW_DECK_ZH } from '../../data/site-zh';

export default function FannedWorkflowShowcase({
  locale = 'en',
}: {
  locale?: 'en' | 'zh';
}) {
  const deck = locale === 'zh' ? WORKFLOW_DECK_ZH : WORKFLOW_DECK;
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
      <div className="grid gap-4 lg:relative lg:block lg:h-[395px]">
        {deck.map((card, idx) => {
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
              className={`sp-surface w-full cursor-pointer rounded-2xl p-6 text-left transition-colors duration-200 focus-visible:outline-2 focus-visible:outline-[#1a73e8] lg:absolute lg:top-8 lg:left-1/2 lg:-ml-[220px] lg:w-[440px] ${
                isFront ? 'ring-1 ring-[#2b8cff]/45' : 'opacity-95'
              }`}
            >
              <div className="flex items-center justify-between gap-2">
                <span
                  className="font-mono text-[11px] font-semibold tracking-[0.08em]"
                  style={{ color: card.accent }}
                >
                  {card.eyebrow}
                </span>
                <span className="sp-inset sp-dim rounded-md px-2 py-0.5 font-mono text-[10px]">
                  {card.rows.length} {locale === 'zh' ? '项触发词' : 'triggers'}
                </span>
              </div>

              <h3 className="sp-heading mt-2.5 text-lg font-semibold tracking-[-0.02em]">
                {card.title}
              </h3>

              <div className="mt-5 space-y-2">
                {card.rows.map(row => (
                  <div
                    key={row.trigger}
                    className="sp-inset flex items-center justify-between gap-3 rounded-xl px-3 py-2.5"
                  >
                    <div className="flex min-w-0 items-center gap-2.5">
                      <span
                        className="shrink-0 rounded-md px-2 py-0.5 font-mono text-[11px] font-semibold"
                        style={{
                          backgroundColor: `${card.accent}20`,
                          color: card.accent,
                        }}
                      >
                        {row.trigger}
                      </span>
                      <span className="sp-secondary truncate text-xs font-medium">
                        {row.title}
                      </span>
                    </div>
                    <span className="sp-dim shrink-0 font-mono text-[10.5px]">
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
