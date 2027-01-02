export const IS_MAC = globalThis.process?.platform === 'darwin';

export function notesCmd(key: string): string {
  return IS_MAC ? `⌘${key}` : `Ctrl+${key}`;
}

export function notesCmdShift(key: string): string {
  return IS_MAC ? `⌘⇧${key}` : `Ctrl+Shift+${key}`;
}

export const NOTES_SHELL =
  'w-full h-full rounded-[18px] overflow-hidden bg-[#f8f9fb]/96 dark:bg-[#101216]/96 border border-[#151618]/14 dark:border-white/15 shadow-2xl';

export const SIDEBAR_SHELL =
  'w-[228px] shrink-0 h-full bg-[#eff2f6]/92 dark:bg-[#0b0d11]/92 border-r border-[#151618]/11 dark:border-white/11';

export const QUICK_ACTION_BTN =
  'flex-1 min-w-0 px-2.5 py-1.5 rounded-lg bg-white/90 hover:bg-white dark:bg-white/8 dark:hover:bg-white/13 border border-[#151618]/10 dark:border-white/11 shadow-2xs';

export const PRIMARY_NEW_BTN =
  'flex-1 min-w-0 px-2.5 py-1.5 rounded-lg bg-[#006cec] hover:bg-[#005cd4] dark:bg-[#1e89fd] dark:hover:bg-[#3b98ff] border border-[#005cd4]/45 dark:border-white/16 shadow-2xs';

export const SEARCH_FIELD_WRAP =
  'w-full px-2.5 py-1 rounded-[10px] bg-white/90 dark:bg-white/7 border border-[#151618]/12 dark:border-white/12';

export const TAG_PILL =
  'shrink-0 px-2 py-0.5 rounded-full bg-white/80 hover:bg-white dark:bg-white/7 dark:hover:bg-white/13 border border-[#151618]/9 dark:border-white/11 data-[active]:bg-[#006cec]/15 data-[active]:border-[#006cec]/38 dark:data-[active]:bg-[#1e89fd]/26 dark:data-[active]:border-[#5ca9ff]/45';

export const NOTE_ROW =
  'w-full px-2.5 py-2 rounded-xl bg-transparent hover:bg-[#101215]/6 dark:hover:bg-white/7 border border-transparent data-[active]:bg-white data-[active]:border-[#151618]/12 data-[active]:shadow-2xs dark:data-[active]:bg-[#1c212b] dark:data-[active]:border-white/16';

export const ICON_ACTION_BTN =
  'w-7 h-7 shrink-0 rounded-lg bg-transparent hover:bg-[#101215]/7 dark:hover:bg-white/11 data-[active]:bg-[#006cec]/15 dark:data-[active]:bg-[#1e89fd]/24';

export const MODE_TRACK =
  'shrink-0 p-0.5 rounded-lg bg-[#e4e9ef]/95 dark:bg-white/8 border border-[#151618]/10 dark:border-white/11';

export const MODE_SEG =
  'px-2.5 py-1 rounded-md bg-transparent hover:bg-white/60 dark:hover:bg-white/8 border border-transparent data-[active]:bg-white data-[active]:border-[#151618]/12 data-[active]:shadow-2xs dark:data-[active]:bg-[#222733] dark:data-[active]:border-white/16';

export const TASK_ROW =
  'w-full px-2.5 py-1.5 rounded-lg bg-transparent hover:bg-[#101215]/6 dark:hover:bg-white/8 border border-transparent data-[active]:bg-[#1e8241]/6 dark:data-[active]:bg-[#4ade80]/8';

export const STATUS_SYNC_BTN =
  'shrink-0 px-2 py-0.5 rounded-md bg-[#eaeff4]/95 hover:bg-[#dfe6ee] dark:bg-white/9 dark:hover:bg-white/15 border border-[#151618]/10 dark:border-white/12';

export const INK = 'text-[#0d0e10] dark:text-[#f3f4f6]';
export const INK_SOFT = 'text-[#1d2025] dark:text-[#e2e5ec]';
export const MUTED = 'text-[#4b4f56] dark:text-[#a9afba]';
export const SUBTLE = 'text-[#636870] dark:text-[#8e94a0]';
export const ACCENT = 'text-[#005cd4] dark:text-[#66b1ff]';
