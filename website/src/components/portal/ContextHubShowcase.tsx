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
  const zh = locale === 'zh';
  const providers = zh ? CONTEXT_PROVIDERS_ZH : CONTEXT_PROVIDERS;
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
    <div
      ref={rootRef}
      className="w-full min-w-0 max-w-full overflow-hidden rounded-2xl border border-slate-900/14 bg-[#0d1018] text-[#f4f6fb] shadow-[0_28px_64px_-24px_rgba(15,23,42,0.28)] dark:border-white/[0.09] dark:shadow-[0_28px_70px_-28px_rgba(0,0,0,0.88)]"
    >
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2.5 border-b border-white/[0.08] bg-[#121622] px-3.5 py-2.5 sm:px-5">
        <div className="flex min-w-0 items-center gap-2">
          <span className="h-2 w-2 shrink-0 rounded-full bg-[#10b981]" />
          <span className="truncate font-mono text-xs font-medium text-[#dce2f0]">
            {zh ? '活动窗口 → Tab ⇄ 工具栏' : 'Active Window → Tab ⇄ Strip'}
          </span>
        </div>

        <div
          className="inline-flex min-w-0 flex-wrap items-center gap-1 rounded-xl border border-white/[0.1] bg-[#090b11] p-1"
          role="tablist"
          aria-label={zh ? '前台上下文' : 'Foreground context'}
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
                className={`cursor-pointer rounded-lg px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-[#2b8cff] ${
                  active
                    ? 'bg-[#1a73e8] text-white shadow-[inset_0_1px_0_rgba(255,255,255,0.2)]'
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
        className="min-w-0"
      >
        <ContextHubDesktopSvg
          activeId={activeId}
          current={current}
          locale={locale}
          setActiveId={setActiveId}
        />
        <ContextHubMobileSvg
          activeId={activeId}
          current={current}
          locale={locale}
          setActiveId={setActiveId}
        />
      </div>
    </div>
  );
}
