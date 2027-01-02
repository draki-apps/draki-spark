import type { ContextProviderCard } from '../../data/site';
import { HUB_NODES } from './contextHubNodes';

export function ContextHubMobileSvg({
  activeId,
  current,
  locale = 'en',
  setActiveId,
}: {
  activeId: ContextProviderCard['id'];
  current: ContextProviderCard;
  locale?: 'en' | 'zh';
  setActiveId: (id: ContextProviderCard['id']) => void;
}) {
  const zh = locale === 'zh';
  const centerBadge = zh ? current.label : current.label.toUpperCase();
  const cjkOrMonoFont = zh
    ? 'Geist Variable, system-ui, sans-serif'
    : 'JetBrains Mono Variable, monospace';
  const maxTitleChars = zh ? 22 : 38;

  return (
    <div className="relative block p-4 md:hidden">
      <svg
        viewBox="0 0 360 460"
        className="h-auto w-full"
        role="img"
        aria-label={
          zh
            ? `移动端上下文中心：${current.label}`
            : `Mobile context hub for ${current.label}`
        }
      >
        <rect x="0" y="0" width="360" height="460" rx="14" fill="#0b0d13" />

        {HUB_NODES.map(node => {
          const isSelected = node.id === activeId;
          return (
            <path
              key={node.id}
              d={node.mobile.path}
              fill="none"
              stroke={isSelected ? '#2b8cff' : 'rgba(255,255,255,0.14)'}
              strokeWidth={isSelected ? 2.4 : 1.3}
              strokeLinecap="round"
              className="sp-hub-cable"
            />
          );
        })}

        {HUB_NODES.map(node => {
          const isSelected = node.id === activeId;
          const nodeLabel = zh ? node.labelZh : node.label;
          const nodeSub = zh ? node.subZh : node.sub;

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
                strokeWidth={isSelected ? 1.5 : 1}
              />
              <circle
                cx={node.mobile.x + 14}
                cy={node.mobile.y + 28}
                r="4"
                fill={isSelected ? '#34d399' : '#4b5563'}
              />
              <text
                x={node.mobile.x + 25}
                y={node.mobile.y + 24}
                fill="#f4f6fb"
                fontSize="12.5"
                fontWeight="600"
                fontFamily="Geist Variable, system-ui, sans-serif"
              >
                {nodeLabel}
              </text>
              <text
                x={node.mobile.x + 25}
                y={node.mobile.y + 42}
                fill={isSelected ? '#93c5fd' : '#858da3'}
                fontSize="10.5"
                fontFamily={cjkOrMonoFont}
              >
                {nodeSub}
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
        <rect
          x="28"
          y="188"
          width="68"
          height="22"
          rx="11"
          fill="rgba(43,140,255,0.2)"
          stroke="rgba(43,140,255,0.45)"
        />
        <text
          x="62"
          y="203"
          textAnchor="middle"
          fill="#93c5fd"
          fontSize="10.5"
          fontWeight="600"
          fontFamily={cjkOrMonoFont}
        >
          {centerBadge}
        </text>
        <text
          x="104"
          y="203"
          fill="#d4d9e6"
          fontSize="11"
          fontFamily="JetBrains Mono Variable, monospace"
        >
          {current.source}
        </text>
        <text
          x="30"
          y="226"
          fill="#6ee7b7"
          fontSize="10.5"
          fontFamily={cjkOrMonoFont}
        >
          {current.detected}
        </text>

        {current.boosted.map((row, idx) => {
          const ry = 240 + idx * 64;
          const truncatedTitle =
            row.title.length > maxTitleChars
              ? `${row.title.slice(0, maxTitleChars - 1)}…`
              : row.title;

          return (
            <g key={row.trigger}>
              <rect
                x="28"
                y={ry}
                width="304"
                height="54"
                rx="11"
                fill={
                  idx === 0 ? 'rgba(43,140,255,0.15)' : 'rgba(255,255,255,0.03)'
                }
                stroke={
                  idx === 0 ? 'rgba(43,140,255,0.38)' : 'rgba(255,255,255,0.07)'
                }
              />
              <text
                x="42"
                y={ry + 23}
                fill="#93c5fd"
                fontSize="11"
                fontWeight="600"
                fontFamily={cjkOrMonoFont}
              >
                {row.trigger} · {row.badge}
              </text>
              <text
                x="42"
                y={ry + 41}
                fill="#f4f6fb"
                fontSize="12"
                fontFamily="Geist Variable, system-ui, sans-serif"
              >
                {truncatedTitle}
              </text>
            </g>
          );
        })}
      </svg>

      <div className="pointer-events-none absolute inset-4">
        {HUB_NODES.map(node => {
          const nodeLabel = zh ? node.labelZh : node.label;
          return (
            <button
              key={node.id}
              type="button"
              aria-pressed={node.id === activeId}
              aria-label={
                zh ? `查看${nodeLabel}上下文` : `Inspect ${nodeLabel} context`
              }
              onClick={() => setActiveId(node.id)}
              style={{
                left: `${(node.mobile.x / 360) * 100}%`,
                top: `${(node.mobile.y / 460) * 100}%`,
                width: `${(156 / 360) * 100}%`,
                height: `${(56 / 460) * 100}%`,
              }}
              className="pointer-events-auto absolute cursor-pointer rounded-xl bg-transparent focus-visible:outline-2 focus-visible:outline-[#2b8cff]"
            />
          );
        })}
      </div>
    </div>
  );
}
