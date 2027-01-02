import { useState } from 'react';

const VIM_ROWS = [
  {
    key: '1',
    title: 'Cargo.toml',
    sub: '~/projects/spark · 6.5 KB',
    tag: 'TOML',
  },
  {
    key: '2',
    title: 'release-v0.3.1.zip',
    sub: '6 entries · ZIP-Bomb Safe',
    tag: '28.6 MB',
  },
  {
    key: '3',
    title: 'SHA-256 · Cargo.toml',
    sub: 'Crown single-pass stream',
    tag: 'Hash',
  },
  {
    key: '4',
    title: 'README.md',
    sub: 'Markdown · Syntax preview',
    tag: '8.8 KB',
  },
  {
    key: '5',
    title: 'server-cert.pem',
    sub: 'X.509 ECDSA P-256 · Valid',
    tag: 'Cert',
  },
];

const FOOTER_SLOTS = [
  { key: 'Alt+1', vim: 'A', label: 'Reveal in File Manager' },
  { key: 'Alt+2', vim: 'S', label: 'Open in VS Code' },
  { key: 'Alt+3', vim: 'D', label: 'Copy Path' },
  { key: 'Alt+4', vim: 'F', label: 'Copy Name' },
  { key: 'Alt+5', vim: 'G', label: 'Open Terminal' },
];

export default function KeyboardAndControlsShowcase() {
  const [mode, setMode] = useState<'vim' | 'controls'>('vim');
  const [selectedRow, setSelectedRow] = useState(0);
  const [lastAction, setLastAction] = useState('NORMAL mode · ready to leap');

  const [dark, setDark] = useState(true);
  const [wifi, setWifi] = useState(true);
  const [dockHide, setDockHide] = useState(true);
  const [awake, setAwake] = useState(false);
  const [volume, setVolume] = useState('50%');
  const [dockPos, setDockPos] = useState('Bottom');

  return (
    <div className="sp-surface overflow-hidden rounded-2xl">
      {/* Embedded Header Mode Switcher */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.08] bg-[#141722] px-4 py-3 sm:px-5">
        <div className="flex items-center gap-2 font-mono text-xs text-[#dce2f0]">
          <span
            className={`rounded px-1.5 py-0.5 text-[10px] font-semibold ${
              mode === 'vim'
                ? 'bg-[#f59e0b]/20 text-[#fcd34d]'
                : 'bg-[#2b8cff]/20 text-[#93c5fd]'
            }`}
          >
            {mode === 'vim' ? 'NORMAL' : 'SYS'}
          </span>
          <span>
            {mode === 'vim'
              ? 'Vim / Leap + Alt+1..5'
              : 'Live Inline OS Controls (macOS · Windows · GNOME)'}
          </span>
        </div>

        <div
          className="inline-flex rounded-xl border border-white/[0.08] bg-[#0c0e14] p-1"
          role="tablist"
          aria-label="Keyboard and system control showcase"
        >
          <button
            id="sp-kb-tab-vim"
            type="button"
            role="tab"
            aria-selected={mode === 'vim'}
            aria-controls="sp-kb-panel-vim"
            onClick={() => setMode('vim')}
            className={`cursor-pointer rounded-lg px-3 py-1 text-xs font-medium transition-colors ${
              mode === 'vim'
                ? 'bg-[#2b8cff] text-white'
                : 'text-[#9ea4b8] hover:text-white'
            }`}
          >
            Vim Leap
          </button>
          <button
            id="sp-kb-tab-controls"
            type="button"
            role="tab"
            aria-selected={mode === 'controls'}
            aria-controls="sp-kb-panel-controls"
            onClick={() => setMode('controls')}
            className={`cursor-pointer rounded-lg px-3 py-1 text-xs font-medium transition-colors ${
              mode === 'controls'
                ? 'bg-[#2b8cff] text-white'
                : 'text-[#9ea4b8] hover:text-white'
            }`}
          >
            Inline Controls
          </button>
        </div>
      </div>

      {mode === 'vim' ? (
        <div
          id="sp-kb-panel-vim"
          role="tabpanel"
          aria-labelledby="sp-kb-tab-vim"
          className="p-4 sm:p-5"
        >
          <div className="space-y-1.5">
            {VIM_ROWS.map((row, idx) => {
              const active = idx === selectedRow;
              return (
                <button
                  key={row.key}
                  type="button"
                  onClick={() => {
                    setSelectedRow(idx);
                    setLastAction(`Leapt to #${row.key} · ${row.title}`);
                  }}
                  className={`flex w-full cursor-pointer items-center justify-between gap-3 rounded-xl border px-3 py-2.5 text-left transition-colors ${
                    active
                      ? 'border-[#2b8cff]/40 bg-[#2b8cff]/14'
                      : 'border-white/[0.05] bg-[#0b0e15] hover:border-white/[0.12]'
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-[#f59e0b]/40 bg-[#f59e0b]/18 font-mono text-xs font-bold text-[#fde68a]">
                      {row.key}
                    </span>
                    <div className="min-w-0">
                      <div className="truncate text-sm font-medium text-[#f4f6fb]">
                        {row.title}
                      </div>
                      <div className="truncate font-mono text-[11px] text-[#858da3]">
                        {row.sub}
                      </div>
                    </div>
                  </div>
                  <span className="shrink-0 rounded bg-white/[0.07] px-2 py-0.5 font-mono text-[10.5px] text-[#c7d0e4]">
                    {row.tag}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="mt-4 flex flex-wrap items-center justify-between gap-2 border-t border-white/[0.08] pt-3.5">
            <span className="font-mono text-[11px] text-[#6ee7b7]">
              {lastAction}
            </span>
            <div className="flex flex-wrap items-center gap-1.5">
              {FOOTER_SLOTS.map(slot => (
                <button
                  key={slot.vim}
                  type="button"
                  onClick={() =>
                    setLastAction(
                      `${slot.label} -> ${VIM_ROWS[selectedRow].title}`,
                    )
                  }
                  className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg border border-white/[0.1] bg-white/[0.04] px-2 py-1 text-[11px] text-[#dce2f0] transition-colors hover:border-[#2b8cff]/50 hover:bg-[#2b8cff]/15"
                >
                  <span className="rounded bg-[#f59e0b]/20 px-1 py-0.5 font-mono text-[10px] font-bold text-[#fde68a]">
                    {slot.vim}
                  </span>
                  <span>{slot.label}</span>
                </button>
              ))}
            </div>
          </div>
        </div>
      ) : (
        <div
          id="sp-kb-panel-controls"
          role="tabpanel"
          aria-labelledby="sp-kb-tab-controls"
          className="space-y-2 p-4 sm:p-5"
        >
          {[
            {
              label: 'Dark Mode',
              desc: 'System appearance',
              value: dark,
              set: setDark,
            },
            {
              label: 'Wi-Fi',
              desc: 'Wireless radio',
              value: wifi,
              set: setWifi,
            },
            {
              label: 'Dock Auto-Hide',
              desc: 'Reclaim vertical screen space',
              value: dockHide,
              set: setDockHide,
            },
            {
              label: 'Keep Awake',
              desc: 'Sleep & idle prevention',
              value: awake,
              set: setAwake,
            },
          ].map(ctrl => (
            <div
              key={ctrl.label}
              className="flex items-center justify-between gap-3 rounded-xl border border-white/[0.06] bg-[#0b0e15] px-3.5 py-2.5"
            >
              <div>
                <div className="text-sm font-medium text-[#f4f6fb]">
                  {ctrl.label}
                </div>
                <div className="text-xs text-[#858da3]">{ctrl.desc}</div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={ctrl.value}
                aria-label={ctrl.label}
                onClick={() => ctrl.set(!ctrl.value)}
                className={`relative h-6 w-11 shrink-0 cursor-pointer rounded-full border transition-colors ${
                  ctrl.value
                    ? 'border-[#2b8cff] bg-[#2b8cff]'
                    : 'border-white/15 bg-white/10'
                }`}
              >
                <span
                  className={`block h-4 w-4 rounded-full bg-white transition-transform ${
                    ctrl.value ? 'translate-x-5' : 'translate-x-1'
                  }`}
                />
              </button>
            </div>
          ))}

          <div className="grid gap-2 pt-1 sm:grid-cols-2">
            <div className="flex items-center justify-between gap-2 rounded-xl border border-white/[0.06] bg-[#0b0e15] px-3.5 py-2.5">
              <span className="text-xs font-medium text-[#dce2f0]">Volume</span>
              <div className="flex items-center gap-1">
                {['0%', '50%', '100%'].map(opt => (
                  <button
                    key={opt}
                    type="button"
                    onClick={() => setVolume(opt)}
                    className={`cursor-pointer rounded-md px-2 py-0.5 font-mono text-[11px] transition-colors ${
                      volume === opt
                        ? 'bg-[#2b8cff] text-white'
                        : 'bg-white/[0.06] text-[#9ea4b8] hover:text-white'
                    }`}
                  >
                    {opt}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex items-center justify-between gap-2 rounded-xl border border-white/[0.06] bg-[#0b0e15] px-3.5 py-2.5">
              <span className="text-xs font-medium text-[#dce2f0]">Dock</span>
              <div className="flex items-center gap-1">
                {['Left', 'Bottom', 'Right'].map(opt => (
                  <button
                    key={opt}
                    type="button"
                    onClick={() => setDockPos(opt)}
                    className={`cursor-pointer rounded-md px-2 py-0.5 font-mono text-[11px] transition-colors ${
                      dockPos === opt
                        ? 'bg-[#2b8cff] text-white'
                        : 'bg-white/[0.06] text-[#9ea4b8] hover:text-white'
                    }`}
                  >
                    {opt}
                  </button>
                ))}
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
