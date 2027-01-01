import {
  type HelpCategory,
  type HelpDocMeta,
  HELP_DOCS_META as PART1,
} from './meta-part1';
import { HELP_DOCS_META_PART2 as PART2 } from './meta-part2';

export type { HelpCategory, HelpDocMeta };

export const HELP_DOCS_META: readonly HelpDocMeta[] = [...PART1, ...PART2];

export const HELP_META_BY_ID: Readonly<Record<string, HelpDocMeta>> =
  Object.fromEntries(HELP_DOCS_META.map(entry => [entry.id, entry]));

export function requireHelpMeta(id: string): HelpDocMeta {
  const found = HELP_META_BY_ID[id];
  if (!found) {
    throw new Error(`Missing help metadata for topic "${id}"`);
  }
  return found;
}
