import { useState } from 'react';

interface LocalizedVimRow {
  key: string;
  en: { title: string; sub: string; tag: string };
  zh: { title: string; sub: string; tag: string };
}

const VIM_ROWS: readonly LocalizedVimRow[] = [
  {
    key: '1',
    en: {
      title: 'Ship Spark v0.4 Showcase',
      sub: 'notes/ship-v0-4.md · #work #release',
      tag: 'WebDAV',
    },
    zh: {
      title: 'Spark 新版发布清单',
      sub: 'notes/ship-v0-4.md · #工作 #发布',
      tag: '云同步',
    },
  },
  {
    key: '2',
    en: {
      title: '14.63:1 · WCAG AAA Pass',
      sub: '#1E293B vs #FFFFFF · Contrast check',
      tag: 'AAA',
    },
    zh: {
      title: '14.63:1 · WCAG AAA 级通过',
      sub: '#1E293B vs #FFFFFF · 对比度校验',
      tag: 'AAA',
    },
  },
  {
    key: '3',
    en: {
      title: 'Summary · Cargo.toml',
      sub: 'Local AI summary · Ollama',
      tag: 'gpt',
    },
    zh: {
      title: '摘要 · Cargo.toml',
      sub: '本地 AI 摘要 · Ollama',
      tag: '本地 AI',
    },
  },
  {
    key: '4',
    en: {
      title: 'Cargo.toml',
      sub: '~/projects/spark · Tab ⇄ Files / rg / crate',
      tag: '6.5 KB',
    },
    zh: {
      title: 'Cargo.toml',
      sub: '~/projects/spark · Tab ⇄ 文件 / 全文 / 依赖',
      tag: '6.5 KB',
    },
  },
  {
    key: '5',
    en: {
      title: 'WeChat (微信 · wx)',
      sub: 'Instant Pinyin match · Top pick',
      tag: 'Pinyin',
    },
    zh: {
      title: '微信 (wx)',
      sub: '拼音首字母直达 · 常用置顶',
      tag: '拼音',
    },
  },
];

const FOOTER_SLOTS = [
  { key: 'Alt+1', vim: 'A', en: 'Reveal', zh: '显示文件' },
  { key: 'Alt+2', vim: 'S', en: 'VS Code', zh: 'VS Code' },
  { key: 'Alt+3', vim: 'D', en: 'Copy Path', zh: '复制路径' },
  { key: 'Alt+4', vim: 'F', en: 'Note', zh: '速记' },
  { key: 'Alt+5', vim: 'G', en: 'Terminal', zh: '打开终端' },
] as const;

const DOCK_POSITIONS = [
  { id: 'Left', en: 'Left', zh: '左侧' },
  { id: 'Bottom', en: 'Bottom', zh: '底部' },
  { id: 'Right', en: 'Right', zh: '右侧' },
] as const;

const HEADER_SUBTITLES = {
  vim: {
    en: 'Vim / Leap · Tab ⇄ · Alt+1..5',
    zh: 'Vim 单键行跳转 · Tab ⇄ · Alt+1..5',
  },
  controls: {
    en: 'Inline OS Controls · macOS / Win / Linux',
    zh: '行内系统开关 · macOS / Win / Linux',
  },
} as const;

type VimFeedback =
  | { kind: 'idle' }
  | { kind: 'leap'; rowIndex: number }
  | { kind: 'slot'; slotIndex: number; rowIndex: number };

function formatVimFeedback(feedback: VimFeedback, zh: boolean): string {
  if (feedback.kind === 'idle') {
    return zh ? 'NORMAL 模式 · 按 1–5 单键跳转' : 'NORMAL mode · ready to leap';
  }
  const row = VIM_ROWS[feedback.rowIndex] ?? VIM_ROWS[0];
  const rowCopy = zh ? row.zh : row.en;

  if (feedback.kind === 'leap') {
    return zh
      ? `已跳转至 #${row.key} · ${rowCopy.title}`
      : `Leapt to #${row.key} · ${rowCopy.title}`;
  }
  const slot = FOOTER_SLOTS[feedback.slotIndex] ?? FOOTER_SLOTS[0];
  const slotLabel = zh ? slot.zh : slot.en;
  return zh
    ? `已执行「${slotLabel}」→ ${rowCopy.title}`
    : `${slotLabel} → ${rowCopy.title}`;
}

export default function KeyboardAndControlsShowcase({
  locale = 'en',
}: {
  locale?: 'en' | 'zh';
}) {
  const zh = locale === 'zh';
  const [mode, setMode] = useState<'vim' | 'controls'>('vim');
  const [selectedRow, setSelectedRow] = useState(0);
  const [feedback, setFeedback] = useState<VimFeedback>({ kind: 'idle' });

  const [dark, setDark] = useState(true);
  const [wifi, setWifi] = useState(true);
  const [dockHide, setDockHide] = useState(true);
  const [awake, setAwake] = useState(false);
  const [volume, setVolume] = useState('50%');
  const [dockPos, setDockPos] = useState<'Left' | 'Bottom' | 'Right'>('Bottom');

  const lastAction = formatVimFeedback(feedback, zh);
  const headerSubtitle = HEADER_SUBTITLES[mode][locale];

  return (
    <div className="sp-surface grid w-full min-w-0 max-w-full grid-cols-[minmax(0,1fr)] overflow-hidden rounded-2xl">
      <div className="sp-card-header flex min-w-0 flex-wrap items-center justify-between gap-2.5 px-3.5 py-3 sm:px-5">
        <div className="sp-secondary flex min-w-0 items-center gap-2 font-mono text-xs">
          <span
            className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold ${
              mode === 'vim'
                ? 'bg-[#f59e0b]/20 text-[#b45309] dark:text-[#fcd34d]'
                : 'bg-[#2b8cff]/20 text-[#005cd4] dark:text-[#93c5fd]'
            }`}
          >
            {mode === 'vim' ? 'NORMAL' : 'SYS'}
          </span>
          <span className="min-w-0 truncate">{headerSubtitle}</span>
        </div>

        <div
          className="sp-inset inline-flex min-w-0 shrink-0 rounded-xl p-1"
          role="tablist"
          aria-label={
            zh ? '键盘流与系统开关演示' : 'Keyboard and system control showcase'
          }
        >
          <button
            id="sp-kb-tab-vim"
            type="button"
            role="tab"
            aria-selected={mode === 'vim'}
            aria-controls="sp-kb-panel-vim"
            onClick={() => setMode('vim')}
            className={`cursor-pointer rounded-lg px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-[#1a73e8] sm:px-3 ${
              mode === 'vim' ? 'bg-[#1a73e8] text-white' : 'sp-muted'
            }`}
          >
            {zh ? 'Vim 行跳转' : 'Vim Leap'}
          </button>
          <button
            id="sp-kb-tab-controls"
            type="button"
            role="tab"
            aria-selected={mode === 'controls'}
            aria-controls="sp-kb-panel-controls"
            onClick={() => setMode('controls')}
            className={`cursor-pointer rounded-lg px-2.5 py-1 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-[#1a73e8] sm:px-3 ${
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
          className="min-w-0 p-3.5 sm:p-5"
        >
          <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-1.5">
            {VIM_ROWS.map((row, idx) => {
              const active = idx === selectedRow;
              const copy = zh ? row.zh : row.en;

              return (
                <button
                  key={row.key}
                  type="button"
                  onClick={() => {
                    setSelectedRow(idx);
                    setFeedback({ kind: 'leap', rowIndex: idx });
                  }}
                  className={`flex w-full min-w-0 cursor-pointer items-center justify-between gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-colors focus-visible:outline-2 focus-visible:outline-[#1a73e8] ${
                    active
                      ? 'border-[#1a73e8]/45 bg-[#1a73e8]/12'
                      : 'sp-inset hover:border-[#1a73e8]/30'
                  }`}
                >
                  <div className="flex min-w-0 flex-1 items-center gap-2.5 sm:gap-3">
                    <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-[#f59e0b]/45 bg-[#f59e0b]/18 font-mono text-xs font-bold text-[#b45309] dark:text-[#fde68a]">
                      {row.key}
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="sp-heading truncate text-sm font-medium">
                        {copy.title}
                      </div>
                      <div className="sp-dim truncate font-mono text-[11px]">
                        {copy.sub}
                      </div>
                    </div>
                  </div>
                  <span className="sp-inset sp-secondary shrink-0 rounded px-2 py-0.5 font-mono text-[10.5px]">
                    {copy.tag}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="sp-divider mt-4 flex min-w-0 flex-col gap-2.5 border-t pt-3.5 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between">
            <span className="sp-eyebrow-emerald min-w-0 truncate font-mono text-[11px] font-medium">
              {lastAction}
            </span>
            <div className="flex min-w-0 flex-wrap items-center gap-1.5">
              {FOOTER_SLOTS.map((slot, slotIdx) => {
                const slotLabel = zh ? slot.zh : slot.en;
                return (
                  <button
                    key={slot.vim}
                    type="button"
                    title={slot.key}
                    onClick={() =>
                      setFeedback({
                        kind: 'slot',
                        slotIndex: slotIdx,
                        rowIndex: selectedRow,
                      })
                    }
                    className="sp-inset sp-secondary inline-flex min-w-0 cursor-pointer items-center gap-1.5 rounded-lg px-2 py-1 text-[11px] transition-colors hover:border-[#1a73e8]/50 focus-visible:outline-2 focus-visible:outline-[#1a73e8]"
                  >
                    <span className="shrink-0 rounded bg-[#f59e0b]/20 px-1 py-0.5 font-mono text-[10px] font-bold text-[#b45309] dark:text-[#fde68a]">
                      {slot.vim}
                    </span>
                    <span className="truncate">{slotLabel}</span>
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      ) : (
        <div
          id="sp-kb-panel-controls"
          role="tabpanel"
          aria-labelledby="sp-kb-tab-controls"
          className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-2 p-3.5 sm:p-5"
        >
          {[
            {
              label: zh ? '深色模式' : 'Dark Mode',
              desc: zh ? '系统外观实时切换' : 'System appearance',
              value: dark,
              set: setDark,
            },
            {
              label: 'Wi-Fi',
              desc: zh ? '无线网络开关' : 'Wireless radio',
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
              label: zh ? '保持唤醒' : 'Keep Awake',
              desc: zh ? '阻止显示器休眠' : 'Sleep & idle prevention',
              value: awake,
              set: setAwake,
            },
          ].map(ctrl => (
            <div
              key={ctrl.label}
              className="sp-inset flex min-w-0 items-center justify-between gap-3 rounded-xl px-3.5 py-2.5"
            >
              <div className="min-w-0 flex-1">
                <div className="sp-heading truncate text-sm font-medium">
                  {ctrl.label}
                </div>
                <div className="sp-dim truncate text-xs">{ctrl.desc}</div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={ctrl.value}
                aria-label={ctrl.label}
                onClick={() => ctrl.set(!ctrl.value)}
                className={`relative h-6 w-11 shrink-0 cursor-pointer rounded-full border transition-colors focus-visible:outline-2 focus-visible:outline-[#1a73e8] ${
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

          <div className="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-2 pt-1 sm:grid-cols-2">
            <div className="sp-inset flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-xl px-3.5 py-2.5">
              <span className="sp-secondary text-xs font-medium">
                {zh ? '音量' : 'Volume'}
              </span>
              <div className="flex min-w-0 flex-wrap items-center gap-1">
                {['0%', '50%', '100%'].map(opt => (
                  <button
                    key={opt}
                    type="button"
                    aria-pressed={volume === opt}
                    onClick={() => setVolume(opt)}
                    className={`sp-tabular cursor-pointer rounded-md px-2 py-0.5 font-mono text-[11px] transition-colors focus-visible:outline-2 focus-visible:outline-[#1a73e8] ${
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

            <div className="sp-inset flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-xl px-3.5 py-2.5">
              <span className="sp-secondary text-xs font-medium">
                {zh ? '程序坞' : 'Dock'}
              </span>
              <div className="flex min-w-0 flex-wrap items-center gap-1">
                {DOCK_POSITIONS.map(opt => (
                  <button
                    key={opt.id}
                    type="button"
                    aria-pressed={dockPos === opt.id}
                    onClick={() => setDockPos(opt.id)}
                    className={`cursor-pointer rounded-md px-2 py-0.5 text-[11px] font-medium transition-colors focus-visible:outline-2 focus-visible:outline-[#1a73e8] ${
                      dockPos === opt.id
                        ? 'bg-[#1a73e8] text-white'
                        : 'sp-muted bg-black/5 dark:bg-white/[0.06]'
                    }`}
                  >
                    {zh ? opt.zh : opt.en}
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
