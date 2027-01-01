import type { ContextProviderCard } from '../../data/site';
import { HUB_NODES } from './contextHubNodes';

export function ContextHubMobileSvg({
  activeId,
  current,
}: {
  activeId: ContextProviderCard['id'];
  current: ContextProviderCard;
}) {
  const nodes = HUB_NODES;
  return (
    <>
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
    </>
  );
}
