#!/usr/bin/env node
// Let Draki <Image handle={item.field}> bind list-row image paths on disk.
// Draki 0.2 only accepts state handles for <Image handle={...}> and emits cloned Strings
// as embedded assets; loop-item paths are emitted as PathBuf values so GPUI loads them from disk.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const propLowerPath = path.join(root, "node_modules/@draki/core/dist/guard/prop_lower.js");
const emitImagePath = path.join(root, "node_modules/@draki/gpui-core/dist/emit/widgets_controls.js");

const HANDLE_NEEDLE = `      if (canonicalKey === "each" && binding?.kind === "loop_item") {
        return { kind: "loop_item", var_name: binding.varName, path: binding.path };
      }`;
const HANDLE_INSERT = `      if (canonicalKey === "handle" && binding?.kind === "loop_item") {
        return { kind: "loop_item", var_name: binding.varName, path: binding.path };
      }
      if (canonicalKey === "each" && binding?.kind === "loop_item") {
        return { kind: "loop_item", var_name: binding.varName, path: binding.path };
      }`;

const IMAGE_NEEDLE = `  } else if (handle?.kind === "state") {
    imgSource = \`\${emitStatePathExpr(handle.path, ctx, handle.source, handle.index_var, handle.key_expr)}.clone()\`;
  } else {`;
const IMAGE_INSERT = `  } else if (handle?.kind === "state") {
    imgSource = \`\${emitStatePathExpr(handle.path, ctx, handle.source, handle.index_var, handle.key_expr)}.clone()\`;
  } else if (handle?.kind === "loop_item") {
    imgSource = \`std::path::PathBuf::from(\${loopItemExpr(handle.var_name, handle.path)}.clone())\`;
  } else {`;

function patchFile(filePath, needle, replacement, label) {
  const raw = fs.readFileSync(filePath, "utf8");
  const normalized = raw.replace(/\r\n/g, "\n");
  if (normalized.includes(replacement)) {
    console.log(`${label}: already patched`);
    return;
  }
  if (!normalized.includes(needle)) {
    console.error(`${label}: expected snippet missing in ${filePath}`);
    process.exit(1);
  }
  fs.writeFileSync(filePath, normalized.replace(needle, replacement), "utf8");
  console.log(`${label}: patched`);
}

patchFile(propLowerPath, HANDLE_NEEDLE, HANDLE_INSERT, "prop_lower");
patchFile(emitImagePath, IMAGE_NEEDLE, IMAGE_INSERT, "emitImage");
