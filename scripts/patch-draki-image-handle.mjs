#!/usr/bin/env node
// Let Draki <Image handle={...}> load disk paths for both loop items and state.
// Draki 0.2 emits handle strings as embedded asset names. Spark only uses
// <Image handle> for files on disk (result icons and rich previews), never for
// bundled asset ids — those stay on <Image src="..."> / SVG components.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const propLowerPath = path.join(
  root,
  'node_modules/@draki/core/dist/guard/prop_lower.js',
);
const emitImagePath = path.join(
  root,
  'node_modules/@draki/gpui-core/dist/emit/widgets_controls.js',
);

const HANDLE_NEEDLE = `      if (canonicalKey === "each" && binding?.kind === "loop_item") {
        return { kind: "loop_item", var_name: binding.varName, path: binding.path };
      }`;
const HANDLE_INSERT = `      if (canonicalKey === "handle" && binding?.kind === "loop_item") {
        return { kind: "loop_item", var_name: binding.varName, path: binding.path };
      }
      if (canonicalKey === "each" && binding?.kind === "loop_item") {
        return { kind: "loop_item", var_name: binding.varName, path: binding.path };
      }`;

const STATE_EXPR =
  'emitStatePathExpr(handle.path, ctx, handle.source, handle.index_var, handle.key_expr)';
const LOOP_EXPR = 'loopItemExpr(handle.var_name, handle.path)';
const STATE_STRING = `    imgSource = \`\${${STATE_EXPR}}.clone()\`;`;
const STATE_PATH = `    imgSource = \`std::path::PathBuf::from(\${${STATE_EXPR}}.clone())\`;`;
const LOOP_PATH = `    imgSource = \`std::path::PathBuf::from(\${${LOOP_EXPR}}.clone())\`;`;

const IMAGE_UNPATCHED = `  } else if (handle?.kind === "state") {
${STATE_STRING}
  } else {`;
const IMAGE_LOOP_ONLY = `  } else if (handle?.kind === "state") {
${STATE_STRING}
  } else if (handle?.kind === "loop_item") {
${LOOP_PATH}
  } else {`;
const IMAGE_PATCHED = `  } else if (handle?.kind === "state") {
${STATE_PATH}
  } else if (handle?.kind === "loop_item") {
${LOOP_PATH}
  } else {`;

function patchFile(filePath, needle, replacement, label) {
  const raw = fs.readFileSync(filePath, 'utf8');
  const normalized = raw.replace(/\r\n/g, '\n');
  if (normalized.includes(replacement)) {
    console.log(`${label}: already patched`);
    return;
  }
  if (!normalized.includes(needle)) {
    console.error(`${label}: expected snippet missing in ${filePath}`);
    process.exit(1);
  }
  fs.writeFileSync(filePath, normalized.replace(needle, replacement), 'utf8');
  console.log(`${label}: patched`);
}

function patchImageEmit() {
  const raw = fs.readFileSync(emitImagePath, 'utf8').replace(/\r\n/g, '\n');
  if (raw.includes(IMAGE_PATCHED)) {
    console.log('emitImage: already patched');
    return;
  }
  const needle = raw.includes(IMAGE_LOOP_ONLY)
    ? IMAGE_LOOP_ONLY
    : raw.includes(IMAGE_UNPATCHED)
      ? IMAGE_UNPATCHED
      : null;
  if (!needle) {
    console.error(`emitImage: expected snippet missing in ${emitImagePath}`);
    process.exit(1);
  }
  fs.writeFileSync(emitImagePath, raw.replace(needle, IMAGE_PATCHED), 'utf8');
  console.log('emitImage: patched');
}

patchFile(propLowerPath, HANDLE_NEEDLE, HANDLE_INSERT, 'prop_lower');
patchImageEmit();
