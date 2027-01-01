import { animate, createScope, svg } from 'animejs';
import { useEffect, useRef, useState } from 'react';
import { CONTEXT_PROVIDERS, type ContextProviderCard } from '../../data/site';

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

  const nodes: {
    id: ContextProviderCard['id'];
    label: string;
    sub: string;
    desktop: { x: number; y: number; path: string };
    mobile: { x: number; y: number; path: string };
  }[] = [
    {
      id: 'finder',
      label: 'Finder & Files',
      sub: 'Multi-select',
      desktop: { x: 24, y: 34, path: 'M 214 68 C 296 68, 304 166, 378 166' },
      mobile: { x: 18, y: 18, path: 'M 94 74 C 94 128, 150 132, 150 176' },
    },
    {
      id: 'browser',
      label: 'Live Browser',
      sub: 'Active URL',
      desktop: { x: 24, y: 122, path: 'M 214 156 C 288 156, 304 186, 378 186' },
      mobile: { x: 186, y: 18, path: 'M 266 74 C 266 128, 210 132, 210 176' },
    },
    {
      id: 'terminal',
      label: 'Terminal',
      sub: 'Live cwd',
      desktop: { x: 24, y: 210, path: 'M 214 244 C 288 244, 304 206, 378 206' },
      mobile: { x: 18, y: 92, path: 'M 94 148 C 94 168, 162 162, 162 176' },
    },
    {
      id: 'editor',
      label: 'Code Editors',
      sub: 'Workspace',
      desktop: { x: 24, y: 298, path: 'M 214 332 C 296 332, 304 226, 378 226' },
      mobile: { x: 186, y: 92, path: 'M 266 148 C 266 168, 198 162, 198 176' },
    },
  ];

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
                type="button"
                role="tab"
                aria-selected={active}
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

      {/* Desktop Unified Horizontal Hub-and-Spoke SVG (>= md) */}
      <div className="relative hidden p-5 md:block">
        <svg
          viewBox="0 0 880 392"
          className="h-auto w-full"
          role="img"
          aria-label={`Spark context hub showing ${current.label} feeding ranked results`}
        >
          <defs>
            <radialGradient id="sp-hub-glow" cx="55%" cy="50%" r="48%">
              <stop offset="0%" stopColor="#2b8cff" stopOpacity="0.22" />
              <stop offset="100%" stopColor="#2b8cff" stopOpacity="0" />
            </radialGradient>
          </defs>

          <rect x="0" y="0" width="880" height="392" rx="16" fill="#0b0d13" />
          <rect
            x="280"
            y="0"
            width="600"
            height="392"
            fill="url(#sp-hub-glow)"
          />

          {/* Converging Cables */}
          {nodes.map(node => {
            const isSelected = node.id === activeId;
            return (
              <path
                key={node.id}
                d={node.desktop.path}
                fill="none"
                stroke={isSelected ? '#2b8cff' : 'rgba(255,255,255,0.14)'}
                strokeWidth={isSelected ? 2.5 : 1.4}
                strokeLinecap="round"
                className="sp-hub-cable"
              />
            );
          })}

          {/* Left Context Source Nodes */}
          {nodes.map(node => {
            const isSelected = node.id === activeId;
            return (
              <g key={node.id}>
                <rect
                  x={node.desktop.x}
                  y={node.desktop.y}
                  width="190"
                  height="68"
                  rx="14"
                  fill={isSelected ? 'rgba(43,140,255,0.15)' : '#131722'}
                  stroke={isSelected ? '#2b8cff' : 'rgba(255,255,255,0.1)'}
                  strokeWidth={isSelected ? 1.6 : 1}
                />
                <circle
                  cx={node.desktop.x + 22}
                  cy={node.desktop.y + 34}
                  r="5"
                  fill={isSelected ? '#34d399' : '#4b5563'}
                />
                <text
                  x={node.desktop.x + 38}
                  y={node.desktop.y + 30}
                  fill="#f4f6fb"
                  fontSize="14"
                  fontWeight="600"
                  fontFamily="Geist Variable, sans-serif"
                >
                  {node.label}
                </text>
                <text
                  x={node.desktop.x + 38}
                  y={node.desktop.y + 50}
                  fill={isSelected ? '#93c5fd' : '#858da3'}
                  fontSize="11.5"
                  fontFamily="JetBrains Mono Variable, monospace"
                >
                  {node.sub}
                </text>
              </g>
            );
          })}

          {/* Right Unified Spark Central Launcher */}
          <rect
            x="378"
            y="26"
            width="476"
            height="340"
            rx="20"
            fill="#111521"
            stroke="rgba(255,255,255,0.14)"
            strokeWidth="1.2"
          />
          <rect
            x="394"
            y="44"
            width="444"
            height="44"
            rx="12"
            fill="#0b0e16"
            stroke="rgba(255,255,255,0.08)"
          />
          <rect
            x="404"
            y="53"
            width="92"
            height="26"
            rx="13"
            fill="rgba(43,140,255,0.2)"
            stroke="rgba(43,140,255,0.45)"
          />
          <text
            x="450"
            y="70"
            textAnchor="middle"
            fill="#93c5fd"
            fontSize="11.5"
            fontWeight="600"
            fontFamily="JetBrains Mono Variable, monospace"
          >
            {current.id.toUpperCase()}
          </text>
          <text
            x="510"
            y="70"
            fill="#d4d9e6"
            fontSize="12.5"
            fontFamily="JetBrains Mono Variable, monospace"
          >
            {current.source}
          </text>

          <text
            x="398"
            y="112"
            fill="#6ee7b7"
            fontSize="11"
            fontFamily="JetBrains Mono Variable, monospace"
          >
            {current.detected}
          </text>

          {current.boosted.map((row, idx) => {
            const ry = 128 + idx * 72;
            const first = idx === 0;
            return (
              <g key={row.trigger}>
                <rect
                  x="394"
                  y={ry}
                  width="444"
                  height="60"
                  rx="13"
                  fill={
                    first ? 'rgba(43,140,255,0.14)' : 'rgba(255,255,255,0.03)'
                  }
                  stroke={
                    first ? 'rgba(43,140,255,0.38)' : 'rgba(255,255,255,0.06)'
                  }
                />
                <rect
                  x="408"
                  y={ry + 16}
                  width="48"
                  height="28"
                  rx="8"
                  fill="#0b0e16"
                  stroke="rgba(255,255,255,0.1)"
                />
                <text
                  x="432"
                  y={ry + 34}
                  textAnchor="middle"
                  fill="#93c5fd"
                  fontSize="11.5"
                  fontWeight="600"
                  fontFamily="JetBrains Mono Variable, monospace"
                >
                  {row.trigger}
                </text>
                <text
                  x="470"
                  y={ry + 35}
                  fill="#f4f6fb"
                  fontSize="13"
                  fontWeight="500"
                  fontFamily="Geist Variable, sans-serif"
                >
                  {row.title}
                </text>
                <rect
                  x="752"
                  y={ry + 18}
                  width="74"
                  height="24"
                  rx="7"
                  fill="rgba(255,255,255,0.07)"
                />
                <text
                  x="789"
                  y={ry + 34}
                  textAnchor="middle"
                  fill="#cbd5e1"
                  fontSize="10.5"
                  fontFamily="JetBrains Mono Variable, monospace"
                >
                  {row.badge}
                </text>
              </g>
            );
          })}
        </svg>

        {/* Accessible native button overlays positioned over left SVG nodes */}
        <div className="pointer-events-none absolute inset-5">
          {nodes.map((node, idx) => (
            <button
              key={node.id}
              type="button"
              aria-label={`Inspect ${node.label} context`}
              onClick={() => setActiveId(node.id)}
              style={{
                left: '2.7%',
                top: `${8.6 + idx * 22.4}%`,
                width: '21.6%',
                height: '17.4%',
              }}
              className="pointer-events-auto absolute cursor-pointer rounded-xl bg-transparent focus-visible:outline-2 focus-visible:outline-[#2b8cff]"
            />
          ))}
        </div>
      </div>

      {/* Dedicated Vertical Mobile Diagram (< md) */}
      <div className="block p-4 md:hidden">
        <svg
          viewBox="0 0 360 460"
          className="h-auto w-full"
          role="img"
          aria-label={`Mobile context hub for ${current.label}`}
        >
          <rect x="0" y="0" width="360" height="460" rx="14" fill="#0b0d13" />

          {nodes.map(node => {
            const isSelected = node.id === activeId;
            return (
              <path
                key={node.id}
                d={node.mobile.path}
                fill="none"
                stroke={isSelected ? '#2b8cff' : 'rgba(255,255,255,0.14)'}
                strokeWidth={isSelected ? 2.4 : 1.3}
              />
            );
          })}

          {nodes.map(node => {
            const isSelected = node.id === activeId;
            return (
              <g key={node.id}>
                <rect
                  x={node.mobile.x}
                  y={node.mobile.y}
                  width="156"
                  height="56"
                  rx="12"
                  fill={isSelected ? 'rgba(43,140,255,0.16)' : '#131722'}
                  stroke={isSelected ? '#2b8cff' : 'rgba(255,255,255,0.1)'}
                />
                <text
                  x={node.mobile.x + 14}
                  y={node.mobile.y + 25}
                  fill="#f4f6fb"
                  fontSize="13"
                  fontWeight="600"
                  fontFamily="Geist Variable, sans-serif"
                >
                  {node.label}
                </text>
                <text
                  x={node.mobile.x + 14}
                  y={node.mobile.y + 43}
                  fill={isSelected ? '#93c5fd' : '#858da3'}
                  fontSize="11"
                  fontFamily="JetBrains Mono Variable, monospace"
                >
                  {node.sub}
                </text>
              </g>
            );
          })}

          <rect
            x="16"
            y="176"
            width="328"
            height="268"
            rx="16"
            fill="#111521"
            stroke="rgba(255,255,255,0.14)"
          />
          <text
            x="30"
            y="204"
            fill="#93c5fd"
            fontSize="11.5"
            fontWeight="600"
            fontFamily="JetBrains Mono Variable, monospace"
          >
            {current.source}
          </text>
          <text
            x="30"
            y="224"
            fill="#6ee7b7"
            fontSize="10.5"
            fontFamily="JetBrains Mono Variable, monospace"
          >
            {current.detected}
          </text>

          {current.boosted.map((row, idx) => {
            const ry = 240 + idx * 64;
            return (
              <g key={row.trigger}>
                <rect
                  x="28"
                  y={ry}
                  width="304"
                  height="54"
                  rx="11"
                  fill={
                    idx === 0
                      ? 'rgba(43,140,255,0.15)'
                      : 'rgba(255,255,255,0.03)'
                  }
                  stroke={
                    idx === 0
                      ? 'rgba(43,140,255,0.38)'
                      : 'rgba(255,255,255,0.07)'
                  }
                />
                <text
                  x="42"
                  y={ry + 23}
                  fill="#93c5fd"
                  fontSize="11"
                  fontWeight="600"
                  fontFamily="JetBrains Mono Variable, monospace"
                >
                  {row.trigger} · {row.badge}
                </text>
                <text
                  x="42"
                  y={ry + 41}
                  fill="#f4f6fb"
                  fontSize="12"
                  fontFamily="Geist Variable, sans-serif"
                >
                  {row.title.length > 36
                    ? `${row.title.slice(0, 35)}...`
                    : row.title}
                </text>
              </g>
            );
          })}
        </svg>
      </div>
    </div>
  );
}
