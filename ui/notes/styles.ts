export const IS_MAC = globalThis.process?.platform === 'darwin';

export function notesCmd(key: string): string {
  return IS_MAC ? `⌘${key}` : `Ctrl+${key}`;
}

export function notesCmdShift(key: string): string {
  return IS_MAC ? `⌘⇧${key}` : `Ctrl+Shift+${key}`;
}

export const NOTES_SHELL =
  'w-full h-full rounded-[18px] overflow-hidden bg-[#f8f9fb]/95 dark:bg-[#101216]/95 border border-[#151618]/12 dark:border-white/14 shadow-2xl';

export const SIDEBAR_SHELL =
  'w-[228px] shrink-0 h-full bg-[#f1f3f6]/88 dark:bg-[#0b0d10]/88 border-r border-[#151618]/9 dark:border-white/10';

export const QUICK_ACTION_BTN =
  'flex-1 min-w-0 px-2.5 py-1.5 rounded-lg bg-white/86 hover:bg-white dark:bg-white/7 dark:hover:bg-white/12 border border-[#151618]/9 dark:border-white/10 shadow-2xs';

export const PRIMARY_NEW_BTN =
  'flex-1 min-w-0 px-2.5 py-1.5 rounded-lg bg-[#006cec] hover:bg-[#005cd4] dark:bg-[#1e89fd] dark:hover:bg-[#3b98ff] border border-[#005cd4]/40 dark:border-white/14 shadow-2xs';

export const SEARCH_FIELD_WRAP =
  'w-full px-2.5 py-1 rounded-[10px] bg-white/84 dark:bg-white/6 border border-[#151618]/10 dark:border-white/11';

export const TAG_PILL =
  'shrink-0 px-2 py-0.5 rounded-full bg-white/72 hover:bg-white dark:bg-white/6 dark:hover:bg-white/12 border border-[#151618]/8 dark:border-white/10 data-[active]:bg-[#006cec]/14 data-[active]:border-[#006cec]/36 dark:data-[active]:bg-[#1e89fd]/24 dark:data-[active]:border-[#5ca9ff]/42';

export const NOTE_ROW =
  'w-full px-2.5 py-2 rounded-xl bg-transparent hover:bg-[#101215]/5 dark:hover:bg-white/6 border border-transparent data-[active]:bg-white data-[active]:border-[#151618]/10 data-[active]:shadow-2xs dark:data-[active]:bg-[#1c2028] dark:data-[active]:border-white/14';

export const ICON_ACTION_BTN =
  'w-7 h-7 shrink-0 rounded-lg bg-transparent hover:bg-[#101215]/6 dark:hover:bg-white/10 data-[active]:bg-[#006cec]/14 dark:data-[active]:bg-[#1e89fd]/22';

export const MODE_TRACK =
  'shrink-0 p-0.5 rounded-lg bg-[#e6ebf0]/90 dark:bg-white/7 border border-[#151618]/8 dark:border-white/10';

export const MODE_SEG =
  'px-2 py-1 rounded-md bg-transparent hover:bg-white/50 dark:hover:bg-white/6 data-[active]:bg-white data-[active]:shadow-2xs dark:data-[active]:bg-[#232730]';

export const TASK_ROW =
  'w-full px-2.5 py-1.5 rounded-lg bg-transparent hover:bg-[#101215]/4 dark:hover:bg-white/6 border border-transparent';

export const STATUS_SYNC_BTN =
  'shrink-0 px-2 py-0.5 rounded-md bg-[#eef2f6]/90 hover:bg-[#e2e8ef] dark:bg-white/8 dark:hover:bg-white/14 border border-[#151618]/8 dark:border-white/10';

export const INK = 'text-[#0d0e10] dark:text-[#f2f3f5]';
export const INK_SOFT = 'text-[#1d2025] dark:text-[#e2e5ec]';
export const MUTED = 'text-[#5a5c60] dark:text-[#9ea3ad]';
export const SUBTLE = 'text-[#7b8087] dark:text-[#767b85]';
export const ACCENT = 'text-[#005cd4] dark:text-[#66b1ff]';
