#!/usr/bin/env node
// Let <ScrollArea class="px-2.5 py-2 gap-1"> keep row padding and the 4px gap
// while each result stays a direct child, so GPUI ScrollHandle bounds match row indexes.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const layoutPath = path.join(root, "node_modules/@draki/core/dist/primitives/layout.js");

const needle = `const ScrollArea = definePrimitive({
  tag: "ScrollArea",
  allowedProps: /* @__PURE__ */ new Set([
    "id",
    "on_scroll",
    "width",
    "height",`;

const insertion = `const ScrollArea = definePrimitive({
  tag: "ScrollArea",
  allowedProps: /* @__PURE__ */ new Set([
    "id",
    "on_scroll",
    "padding",
    "spacing",
    "width",
    "height",`;

const raw = fs.readFileSync(layoutPath, "utf8").replace(/\r\n/g, "\n");
if (raw.includes(insertion)) {
  console.log("scroll area: already patched");
  process.exit(0);
}
if (!raw.includes(needle)) {
  console.error(`scroll area: expected ScrollArea allowlist missing in ${layoutPath}`);
  process.exit(1);
}
fs.writeFileSync(layoutPath, raw.replace(needle, insertion));
console.log("scroll area: patched");
