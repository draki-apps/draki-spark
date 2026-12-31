#!/usr/bin/env node
// Stash ScrollHandles so arrow keys and Vim paging can read real row bounds.
// Draki's ScrollArea has no scrollToIndex, and page actions cannot see InputHost.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const generated = path.join(root, 'src/generated/mod.rs');
const ids = ['spark-results', 'spark-preview-body'];

function patchId(raw, id) {
  const needle = `inputs.ensure_scroll_handle("page_home_${id}", Some("${id}"));`;
  const insertion = `${needle} crate::results_scroll::observe("${id}", __draki_scroll_handle.clone());`;
  const already = raw.split(insertion).length - 1;
  const found = raw.split(needle).length - 1;
  if (found === 0 && already === 0) {
    console.error(`results scroll: missing ${id} handle`);
    process.exit(1);
  }
  if (found === already) {
    return { raw, patched: 0, total: already };
  }
  let next = '';
  let cursor = 0;
  let patched = 0;
  while (cursor <= raw.length) {
    const at = raw.indexOf(needle, cursor);
    if (at === -1) {
      next += raw.slice(cursor);
      break;
    }
    next += raw.slice(cursor, at);
    const tail = raw.slice(
      at + needle.length,
      at + needle.length + insertion.length,
    );
    if (tail.startsWith(insertion.slice(needle.length))) {
      next += needle;
    } else {
      next += insertion;
      patched += 1;
    }
    cursor = at + needle.length;
  }
  return { raw: next, patched, total: already + patched };
}

const raw = fs.readFileSync(generated, 'utf8');
let next = raw;
const notes = [];
for (const id of ids) {
  const result = patchId(next, id);
  next = result.raw;
  notes.push(
    `${id}: ${result.patched === 0 ? 'already patched' : 'patched'} (${result.total})`,
  );
}
if (next !== raw) {
  fs.writeFileSync(generated, next);
}
console.log(`results scroll: ${notes.join('; ')}`);
