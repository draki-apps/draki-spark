#!/usr/bin/env node
// Route spark-host plugin events for the primary launcher only.
// refresh-summon re-reads a pending summon even when the panel is already key.
// quick-look opens the macOS QLPreviewPanel through GPUI's window.preview_file.
// Settings and any future window must not handle these events.
//
// Vim / Leap: while Normal mode is active, move GPUI focus off the search field
// so macOS IME cannot swallow Leap keys. Closing Settings or a fresh summon
// puts the caret back in the field.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const generated = path.join(root, 'src/generated/mod.rs');

const pluginNeedle = `            AppCommand::Plugin(reply) => {
                let result_msg = if __draki_is_plugin_result_kind(&reply.kind) {`;
const pluginLegacy = `            AppCommand::Plugin(reply) => {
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
const pluginInsertion = `            AppCommand::Plugin(reply) => {
                if reply.plugin == "spark-host"
                    && self.window_label == draki_runtime::PRIMARY_WINDOW_LABEL
                {
                    if reply.kind == "refresh-summon" {
                        self.dispatch(
                            AppMessage::PageHome(page_home_combined::Message::Data(
                                page_home_msg::Message::RefreshSummon,
                            )),
                            window,
                            cx,
                        );
                        return;
                    }
                    if reply.kind == "quick-look" {
                        crate::window_focus::note_quick_look_opened();
                        #[cfg(target_os = "macos")]
                        {
                            let __spark_quick_look_keys =
                                crate::window_focus::push_quick_look_dismiss_keys(cx);
                            window.preview_file(
                                std::path::Path::new(&reply.payload),
                                &crate::window_focus::QuickLook,
                            );
                            crate::window_focus::pop_quick_look_dismiss_keys(
                                cx,
                                __spark_quick_look_keys,
                            );
                        }
                        return;
                    }
                }
                let result_msg = if __draki_is_plugin_result_kind(&reply.kind) {`;

const dispatchNeedle = `        let is_theme_msg = msg.contains_theme_msg();
        let effect = self.state.apply(msg);
        if is_theme_msg {
            if matches!(self.state.theme_pref, ThemePreference::System) {
                self.state.theme_mode = draki_gpui_core::sync_system_theme(Some(window), cx);`;
const dispatchInsertion = `        let is_theme_msg = msg.contains_theme_msg();
        let PageState::Home(__spark_home) = &self.state.page;
        let __spark_overlay_before =
            __spark_home.data.show_settings || __spark_home.data.show_onboarding;
        let __spark_focus_query = __spark_message_focuses_query(&msg, __spark_overlay_before);
        let effect = self.state.apply(msg);
        if is_theme_msg {
            if matches!(self.state.theme_pref, ThemePreference::System) {
                self.state.theme_mode = draki_gpui_core::sync_system_theme(Some(window), cx);`;

const effectNeedle = `        self.run_effect(effect, Some(window), cx);
        cx.notify();
    }

    fn dispatch_async(`;
const effectInsertion = `        self.run_effect(effect, Some(window), cx);
        __spark_sync_vim_focus(self, window, cx, __spark_focus_query);
        cx.notify();
    }

    fn dispatch_async(`;

const helpers = `fn __spark_message_focuses_query(msg: &AppMessage, overlay_before: bool) -> bool {
    fn page(msg: &page_home_combined::Message, overlay_before: bool) -> bool {
        match msg {
            page_home_combined::Message::Data(page_home_msg::Message::RefreshSummon) => true,
            page_home_combined::Message::Data(page_home_msg::Message::HandleEscape) => overlay_before,
            page_home_combined::Message::Batch(items) => {
                items.iter().any(|item| page(item, overlay_before))
            }
            _ => false,
        }
    }
    match msg {
        AppMessage::PageHome(inner) => page(inner, overlay_before),
        AppMessage::Batch(items) => items
            .iter()
            .any(|item| __spark_message_focuses_query(item, overlay_before)),
        _ => false,
    }
}

fn __spark_sync_vim_focus(
    app: &mut App,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<App>,
    focus_query: bool,
) {
    let PageState::Home(home) = &app.state.page;
    if home.data.show_settings || home.data.show_onboarding {
        return;
    }
    if home.data.vim_normal {
        window.focus(&app.shortcut_focus, cx);
        return;
    }
    if focus_query {
        app.inputs.focus_by_id("spark-query", window, cx);
    }
}

`;

function replaceOnce(raw, needle, replacement, label) {
  if (raw.includes(replacement)) {
    console.log(`${label}: already patched`);
    return raw;
  }
  const found = raw.split(needle).length - 1;
  if (found !== 1) {
    console.error(`${label}: expected 1 snippet, found ${found}`);
    process.exit(1);
  }
  console.log(`${label}: patched`);
  return raw.replace(needle, replacement);
}

let raw = fs.readFileSync(generated, 'utf8').replace(/\r\n/g, '\n');
const original = raw;

if (raw.includes(pluginInsertion)) {
  console.log('summon refresh: already patched');
} else if (raw.includes(pluginLegacy)) {
  raw = raw.replace(pluginLegacy, pluginInsertion);
  console.log('summon refresh: upgraded');
} else {
  raw = replaceOnce(raw, pluginNeedle, pluginInsertion, 'summon refresh');
}

if (!raw.includes('fn __spark_sync_vim_focus')) {
  const anchor = 'pub struct App {';
  const found = raw.split(anchor).length - 1;
  if (found !== 1) {
    console.error(`vim focus helpers: expected 1 App struct, found ${found}`);
    process.exit(1);
  }
  raw = raw.replace(anchor, `${helpers}${anchor}`);
  console.log('vim focus helpers: patched');
} else {
  console.log('vim focus helpers: already patched');
}

raw = replaceOnce(raw, dispatchNeedle, dispatchInsertion, 'vim focus dispatch');
raw = replaceOnce(raw, effectNeedle, effectInsertion, 'vim focus effect');

if (raw !== original) {
  fs.writeFileSync(generated, raw);
}
