#!/usr/bin/env node
// Stash the spark-results ScrollHandle so arrow keys can read real row bounds.
// Draki's ScrollArea has no scrollToIndex, and page actions cannot see InputHost.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const generated = path.join(root, "src/generated/mod.rs");
const needle =
  'inputs.ensure_scroll_handle("page_home_spark-results", Some("spark-results"));';
const insertion =
  `${needle} crate::results_scroll::observe("spark-results", __draki_scroll_handle.clone());`;

const raw = fs.readFileSync(generated, "utf8");
const patched = raw.split(insertion).length - 1;
if (patched === 2) {
  console.log("results scroll: already patched");
  process.exit(0);
}
if (patched !== 0) {
  console.error(`results scroll: expected 0 or 2 patched handles, found ${patched}`);
  process.exit(1);
}
const found = raw.split(needle).length - 1;
if (found !== 2) {
  console.error(`results scroll: expected 2 spark-results handles, found ${found}`);
  process.exit(1);
}
fs.writeFileSync(generated, raw.replaceAll(needle, insertion));
console.log("results scroll: patched");
