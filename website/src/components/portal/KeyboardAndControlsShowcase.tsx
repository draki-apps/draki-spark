import { useState } from 'react';

const VIM_ROWS = [
  {
    key: '1',
    title: 'Ship Spark v0.4 Showcase',
    sub: 'notes/ship-v0-4.md · #work #release',
    tag: 'WebDAV',
  },
  {
    key: '2',
    title: '14.63:1 · WCAG AAA Pass',
    sub: '#1E293B vs #FFFFFF · Contrast Audit',
    tag: 'AAA',
  },
  {
    key: '3',
    title: 'Summary · Cargo.toml',
    sub: 'Quick AI · Ollama / Keychain BYOK',
    tag: 'gpt',
  },
  {
    key: '4',
    title: 'Cargo.toml',
    sub: '~/projects/spark · Tab ⇄ Files / rg / crate',
    tag: '6.5 KB',
  },
  {
    key: '5',
    title: 'WeChat (微信 · wx)',
    sub: '0ms SQLite Frecency · Latched 2x',
    tag: 'Pinyin',
  },
];

const FOOTER_SLOTS = [
  { key: 'Alt+1', vim: 'A', label: 'Reveal / Copy' },
  { key: 'Alt+2', vim: 'S', label: 'Open in VS Code' },
  { key: 'Alt+3', vim: 'D', label: 'Copy Path' },
  { key: 'Alt+4', vim: 'F', label: 'Quick Note' },
  { key: 'Alt+5', vim: 'G', label: 'Open Terminal' },
];

export default function KeyboardAndControlsShowcase({
  locale = 'en',
}: {
  locale?: 'en' | 'zh';
}) {
  const zh = locale === 'zh';
  const [mode, setMode] = useState<'vim' | 'controls'>('vim');
  const [selectedRow, setSelectedRow] = useState(0);
  const [lastAction, setLastAction] = useState(
    zh ? 'NORMAL 模式 · 按 1-9 行跳转' : 'NORMAL mode · ready to leap',
  );

  const [dark, setDark] = useState(true);
  const [wifi, setWifi] = useState(true);
  const [dockHide, setDockHide] = useState(true);
  const [awake, setAwake] = useState(false);
  const [volume, setVolume] = useState('50%');
  const [dockPos, setDockPos] = useState('Bottom');

  return (
    <div className="sp-surface overflow-hidden rounded-2xl">
      <div className="sp-card-header flex flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-5">
        <div className="sp-secondary flex items-center gap-2 font-mono text-xs">
          <span
            className={`rounded px-1.5 py-0.5 text-[10px] font-semibold ${
              mode === 'vim'
                ? 'bg-[#f59e0b]/20 text-[#b45309] dark:text-[#fcd34d]'
                : 'bg-[#2b8cff]/20 text-[#005cd4] dark:text-[#93c5fd]'
            }`}
          >
            {mode === 'vim' ? 'NORMAL' : 'SYS'}
          </span>
          <span>
            {mode === 'vim'
              ? zh
                ? 'Vim / Leap + Tab ⇄ + Alt+1..5'
                : 'Vim / Leap + Tab ⇄ + Alt+1..5'
              : zh
                ? '行内系统开关 (macOS · Windows · GNOME)'
                : 'Live Inline OS Controls (macOS · Windows · GNOME)'}
          </span>
        </div>

        <div
          className="sp-inset inline-flex rounded-xl p-1"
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
              mode === 'vim' ? 'bg-[#1a73e8] text-white' : 'sp-muted'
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
              mode === 'controls' ? 'bg-[#1a73e8] text-white' : 'sp-muted'
            }`}
          >
            {zh ? '系统开关' : 'Inline Controls'}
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
                      ? 'border-[#1a73e8]/45 bg-[#1a73e8]/12'
                      : 'sp-inset hover:border-[#1a73e8]/30'
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-[#f59e0b]/45 bg-[#f59e0b]/18 font-mono text-xs font-bold text-[#b45309] dark:text-[#fde68a]">
                      {row.key}
                    </span>
                    <div className="min-w-0">
                      <div className="sp-heading truncate text-sm font-medium">
                        {row.title}
                      </div>
                      <div className="sp-dim truncate font-mono text-[11px]">
                        {row.sub}
                      </div>
                    </div>
                  </div>
                  <span className="sp-inset sp-secondary shrink-0 rounded px-2 py-0.5 font-mono text-[10.5px]">
                    {row.tag}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="sp-divider mt-4 flex flex-wrap items-center justify-between gap-2 border-t pt-3.5">
            <span className="sp-eyebrow-emerald font-mono text-[11px] font-medium">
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
                  className="sp-inset sp-secondary inline-flex cursor-pointer items-center gap-1.5 rounded-lg px-2 py-1 text-[11px] transition-colors hover:border-[#1a73e8]/50"
                >
                  <span className="rounded bg-[#f59e0b]/20 px-1 py-0.5 font-mono text-[10px] font-bold text-[#b45309] dark:text-[#fde68a]">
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
              label: zh ? '深色模式 (Dark Mode)' : 'Dark Mode',
              desc: zh ? '系统外观实时切换' : 'System appearance',
              value: dark,
              set: setDark,
            },
            {
              label: 'Wi-Fi',
              desc: zh ? '无线网卡开关' : 'Wireless radio',
              value: wifi,
              set: setWifi,
            },
            {
              label: zh ? '程序坞自动隐藏' : 'Dock Auto-Hide',
              desc: zh ? '释放屏幕垂直空间' : 'Reclaim vertical screen space',
              value: dockHide,
              set: setDockHide,
            },
            {
              label: zh ? '保持唤醒 (Keep Awake)' : 'Keep Awake',
              desc: zh ? '阻止显示器休眠' : 'Sleep & idle prevention',
              value: awake,
              set: setAwake,
            },
          ].map(ctrl => (
            <div
              key={ctrl.label}
              className="sp-inset flex items-center justify-between gap-3 rounded-xl px-3.5 py-2.5"
            >
              <div>
                <div className="sp-heading text-sm font-medium">
                  {ctrl.label}
                </div>
                <div className="sp-dim text-xs">{ctrl.desc}</div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={ctrl.value}
                aria-label={ctrl.label}
                onClick={() => ctrl.set(!ctrl.value)}
                className={`relative h-6 w-11 shrink-0 cursor-pointer rounded-full border transition-colors ${
                  ctrl.value
                    ? 'border-[#1a73e8] bg-[#1a73e8]'
                    : 'border-slate-400/40 bg-slate-400/25'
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
            <div className="sp-inset flex items-center justify-between gap-2 rounded-xl px-3.5 py-2.5">
              <span className="sp-secondary text-xs font-medium">
                {zh ? '音量' : 'Volume'}
              </span>
              <div className="flex items-center gap-1">
                {['0%', '50%', '100%'].map(opt => (
                  <button
                    key={opt}
                    type="button"
                    onClick={() => setVolume(opt)}
                    className={`cursor-pointer rounded-md px-2 py-0.5 font-mono text-[11px] transition-colors ${
                      volume === opt
                        ? 'bg-[#1a73e8] text-white'
                        : 'sp-muted bg-black/5 dark:bg-white/[0.06]'
                    }`}
                  >
                    {opt}
                  </button>
                ))}
              </div>
            </div>

            <div className="sp-inset flex items-center justify-between gap-2 rounded-xl px-3.5 py-2.5">
              <span className="sp-secondary text-xs font-medium">Dock</span>
              <div className="flex items-center gap-1">
                {['Left', 'Bottom', 'Right'].map(opt => (
                  <button
                    key={opt}
                    type="button"
                    onClick={() => setDockPos(opt)}
                    className={`cursor-pointer rounded-md px-2 py-0.5 font-mono text-[11px] transition-colors ${
                      dockPos === opt
                        ? 'bg-[#1a73e8] text-white'
                        : 'sp-muted bg-black/5 dark:bg-white/[0.06]'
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
