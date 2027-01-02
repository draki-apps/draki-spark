import { animate, createScope, svg } from 'animejs';
import { useEffect, useRef, useState } from 'react';
import { CONTEXT_PROVIDERS, type ContextProviderCard } from '../../data/site';
import { CONTEXT_PROVIDERS_ZH } from '../../data/site-zh';
import { ContextHubDesktopSvg } from './ContextHubDesktopSvg';
import { ContextHubMobileSvg } from './ContextHubMobileSvg';

export default function ContextHubShowcase({
  locale = 'en',
}: {
  locale?: 'en' | 'zh';
}) {
  const providers = locale === 'zh' ? CONTEXT_PROVIDERS_ZH : CONTEXT_PROVIDERS;
  const [activeId, setActiveId] =
    useState<ContextProviderCard['id']>('browser');
  const rootRef = useRef<HTMLDivElement>(null);

  const current = providers.find(item => item.id === activeId) ?? providers[0];

  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;

    const scope = createScope({ root }).add(() => {
      const paths = root.querySelectorAll<SVGPathElement>('.sp-hub-cable');
      if (paths.length === 0) return;

      const drawables = svg.createDrawable(paths);
      animate(drawables, {
        draw: ['0 0', '0 1'],
        duration: 780,
        delay: (_el, index) => (index ?? 0) * 90,
        ease: 'outQuad',
        onComplete: () => {
          for (const el of paths) {
            el.removeAttribute('stroke-dasharray');
            el.removeAttribute('stroke-dashoffset');
            el.removeAttribute('pathLength');
          }
        },
      });
    });

    return () => scope.revert();
  }, []);

  return (
    <div ref={rootRef} className="sp-surface overflow-hidden rounded-2xl">
      <div className="sp-card-header flex flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-5">
        <div className="flex items-center gap-2">
          <span className="h-2 w-2 rounded-full bg-[#10b981]" />
          <span className="sp-secondary font-mono text-xs font-medium">
            ContextProviderRegistry · Flat Tab ⇄ Pill Strip
          </span>
        </div>

        <div
          className="sp-inset inline-flex flex-wrap items-center gap-1 rounded-xl p-1"
          role="tablist"
          aria-label="Simulated foreground context"
        >
          {providers.map(provider => {
            const active = provider.id === activeId;
            return (
              <button
                key={provider.id}
                id={`sp-ctx-tab-${provider.id}`}
                type="button"
                role="tab"
                aria-selected={active}
                aria-controls="sp-ctx-tabpanel"
                onClick={() => setActiveId(provider.id)}
                className={`cursor-pointer rounded-lg px-2.5 py-1 text-xs font-medium transition-colors ${
                  active
                    ? 'bg-[#1a73e8] text-white'
                    : 'sp-muted hover:opacity-100'
                }`}
              >
                {provider.label}
              </button>
            );
          })}
        </div>
      </div>

      <div
        id="sp-ctx-tabpanel"
        role="tabpanel"
        aria-labelledby={`sp-ctx-tab-${activeId}`}
      >
        <ContextHubDesktopSvg
          activeId={activeId}
          current={current}
          setActiveId={setActiveId}
        />
        <ContextHubMobileSvg activeId={activeId} current={current} />
      </div>
    </div>
  );
}
