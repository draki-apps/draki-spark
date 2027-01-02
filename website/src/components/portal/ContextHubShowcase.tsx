import { animate, createScope, svg } from 'animejs';
import { useEffect, useRef, useState } from 'react';
import { CONTEXT_PROVIDERS, type ContextProviderCard } from '../../data/site';
import { ContextHubDesktopSvg } from './ContextHubDesktopSvg';
import { ContextHubMobileSvg } from './ContextHubMobileSvg';

export default function ContextHubShowcase() {
  const [activeId, setActiveId] =
    useState<ContextProviderCard['id']>('browser');
  const rootRef = useRef<HTMLDivElement>(null);

  const current =
    CONTEXT_PROVIDERS.find(item => item.id === activeId) ??
    CONTEXT_PROVIDERS[0];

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
      {/* Embedded Context Switcher Header */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.08] bg-[#141722] px-4 py-3 sm:px-5">
        <div className="flex items-center gap-2">
          <span className="h-2 w-2 rounded-full bg-[#34d399]" />
          <span className="font-mono text-xs text-[#dce2f0]">
            ContextProviderRegistry
          </span>
        </div>

        <div
          className="inline-flex flex-wrap items-center gap-1 rounded-xl border border-white/[0.08] bg-[#0c0e14] p-1"
          role="tablist"
          aria-label="Simulated foreground context"
        >
          {CONTEXT_PROVIDERS.map(provider => {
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
                    ? 'bg-[#2b8cff] text-white'
                    : 'text-[#9ea4b8] hover:text-white'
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
