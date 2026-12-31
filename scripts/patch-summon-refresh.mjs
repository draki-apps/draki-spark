#!/usr/bin/env node
// Route spark-host/refresh-summon into RefreshSummon even when the panel is already key.
// Draki's generated host handler only matches plugin results; a tray click on a visible
// window would otherwise never re-read the pending summon.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const generated = path.join(root, "src/generated/mod.rs");
const needle = `            AppCommand::Plugin(reply) => {
                let result_msg = if __draki_is_plugin_result_kind(&reply.kind) {`;
const insertion = `            AppCommand::Plugin(reply) => {
                if reply.plugin == "spark-host" && reply.kind == "refresh-summon" {
                    self.dispatch(
                        AppMessage::PageHome(page_home_combined::Message::Data(
                            page_home_msg::Message::RefreshSummon,
                        )),
                        window,
                        cx,
                    );
                    return;
                }
                let result_msg = if __draki_is_plugin_result_kind(&reply.kind) {`;

const raw = fs.readFileSync(generated, "utf8").replace(/\r\n/g, "\n");
if (raw.includes(insertion)) {
  console.log("summon refresh: already patched");
  process.exit(0);
}
const found = raw.split(needle).length - 1;
if (found !== 1) {
  console.error(`summon refresh: expected 1 host plugin arm, found ${found}`);
  process.exit(1);
}
fs.writeFileSync(generated, raw.replace(needle, insertion));
console.log("summon refresh: patched");
