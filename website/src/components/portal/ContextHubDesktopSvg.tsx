import type { ContextProviderCard } from '../../data/site';
import { HUB_NODES } from './contextHubNodes';

type HubCurrent = ContextProviderCard;

export function ContextHubDesktopSvg({
  activeId,
  current,
  setActiveId,
}: {
  activeId: ContextProviderCard['id'];
  current: HubCurrent;
  setActiveId: (id: ContextProviderCard['id']) => void;
}) {
  const nodes = HUB_NODES;
  return (
    <>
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
    </>
  );
}
