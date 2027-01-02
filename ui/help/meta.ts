import type { SparkI18nKey } from '../../app/i18n';

export type HelpCategory = 'feature' | 'core' | 'wasm';

const TOPICS = [
  ['marks', "mk / '", 'feature'],
  ['hotkeys', 'Alt+Space', 'feature'],
  ['sync', 'Sync', 'feature'],
  ['permissions', 'macOS TCC', 'feature'],
  ['web-search', 'gg / ddg', 'core'],
  ['calculator', '=', 'core'],
  ['clipboard', 'cb', 'core'],
  ['files', 'f / ~ / buf', 'core'],
  ['ai', 'gpt', 'wasm'],
  ['archive-compress', 'zip', 'wasm'],
  ['bitwarden', 'bw', 'wasm'],
  ['bookmarks', 'bm', 'wasm'],
  ['browser-history', 'hist', 'wasm'],
  ['browser-tabs', 'tab', 'wasm'],
  ['case-converter', 'case', 'wasm'],
  ['color-picker', 'color', 'wasm'],
  ['devtools', 'dev', 'wasm'],
  ['docker-manager', 'dk', 'wasm'],
  ['editor-projects', 'proj', 'wasm'],
  ['emoji', 'em', 'wasm'],
  ['github', 'gh', 'wasm'],
  ['hash-tools', 'hash', 'wasm'],
  ['image-tools', 'img', 'wasm'],
  ['jwt-cert', 'jwt', 'wasm'],
  ['k8s-manager', 'k8s', 'wasm'],
  ['kill-process', 'kill', 'wasm'],
  ['live-grep', 'rg', 'wasm'],
  ['menu-bar', 'menu', 'wasm'],
  ['ocr-qr', 'ocr', 'wasm'],
  ['os-system', 'sys', 'wasm'],
  ['pdf-tools', 'pdf', 'wasm'],
  ['pkg-registry', 'crate', 'wasm'],
  ['port-killer', 'port', 'wasm'],
  ['process-manager', 'top', 'wasm'],
  ['qr-code', 'qr', 'wasm'],
  ['quick-notes', 'note', 'wasm'],
  ['quicklinks', 'ql', 'wasm'],
  ['snippets', 'snip', 'wasm'],
  ['ssh-connect', 'ssh', 'wasm'],
  ['tailscale', 'ts', 'wasm'],
  ['tmux', 'tmux', 'wasm'],
  ['totp-vault', 'otp', 'wasm'],
  ['translate', 'tr', 'wasm'],
  ['web-clipper', 'clip', 'wasm'],
  ['window-manager', 'wm', 'wasm'],
  ['window-switcher', 'win', 'wasm'],
] as const;

export type HelpTopicId = (typeof TOPICS)[number][0];

export interface HelpDocMeta {
  id: HelpTopicId;
  trigger: string;
  category: HelpCategory;
  titleKey: SparkI18nKey;
  summaryKey: SparkI18nKey;
}

export const HELP_DOCS_META: readonly HelpDocMeta[] = TOPICS.map(
  ([id, trigger, category]) => ({
    id,
    trigger,
    category,
    titleKey: `help.titles.${id}`,
    summaryKey: `help.summaries.${id}`,
  }),
);

export const HELP_META_BY_ID: Readonly<Record<string, HelpDocMeta>> =
  Object.fromEntries(HELP_DOCS_META.map(entry => [entry.id, entry]));

export function requireHelpMeta(id: string): HelpDocMeta {
  const found = HELP_META_BY_ID[id];
  if (!found) {
    throw new Error(`Missing help metadata for topic "${id}"`);
  }
  return found;
}
