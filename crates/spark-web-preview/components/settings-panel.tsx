import {
  Button,
  batch,
  Column,
  Container,
  Row,
  ScrollArea,
  Spacer,
  Switch,
  Text,
  useTheme,
} from '@draki/core';
import { GearSixIcon } from '@phosphor-icons/react/dist/ssr/GearSix';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { FOOTER_CHIP, SEG_TAB } from './classes';

export function SettingsPanel() {
  const theme = useTheme();
  return (
    <Column class="w-full h-full">
      <Row class="w-full px-5 py-3.5 items-center">
        <Row class="items-center gap-2">
          <GearSixIcon className="size-4 text-[#2b8cff]" />
          <Text
            style={{ fontFamily: geist }}
            class="text-[14px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
          >
            Spark Settings
          </Text>
        </Row>
        <Spacer />
        <Row class="items-center gap-1">
          <Button
            data-active={model.settings_tab.eq('general')}
            onClick={actions.setSettingsTab('general')}
            class={SEG_TAB}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[12px] font-medium text-[#151821] dark:text-[#eceef4]"
            >
              General
            </Text>
          </Button>
          <Button
            data-active={model.settings_tab.eq('plugins')}
            onClick={actions.setSettingsTab('plugins')}
            class={SEG_TAB}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[12px] font-medium text-[#151821] dark:text-[#eceef4]"
            >
              Plugins
            </Text>
          </Button>
          <Button
            data-active={model.settings_tab.eq('shortcuts')}
            onClick={actions.setSettingsTab('shortcuts')}
            class={SEG_TAB}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[12px] font-medium text-[#151821] dark:text-[#eceef4]"
            >
              Shortcuts
            </Text>
          </Button>
          <Button
            data-active={model.settings_tab.eq('help')}
            onClick={actions.setSettingsTab('help')}
            class={SEG_TAB}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[12px] font-medium text-[#151821] dark:text-[#eceef4]"
            >
              Help
            </Text>
          </Button>
        </Row>
      </Row>
      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />

      <ScrollArea class="w-full h-[412px] p-5">
        {model.settings_tab.eq('general').branch(
          <Column class="w-full gap-4">
            <Container class="w-full p-4 rounded-xl bg-white/75 dark:bg-white/5 border border-black/8 dark:border-white/10">
              <Row class="w-full items-center">
                <Column class="gap-0.5">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[13px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                  >
                    Dark Appearance
                  </Text>
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] text-[#5a5c60] dark:text-[#989fae]"
                  >
                    Switch the live GPUI WebAssembly renderer between Dark and
                    Light themes
                  </Text>
                </Column>
                <Spacer />
                {model.dark_mode.branch(
                  <Switch
                    checked={model.dark_mode}
                    onToggle={batch(actions.toggleTheme, theme.set('light'))}
                  />,
                  <Switch
                    checked={model.dark_mode}
                    onToggle={batch(actions.toggleTheme, theme.set('dark'))}
                  />,
                )}
              </Row>
            </Container>

            <Container class="w-full p-4 rounded-xl bg-white/75 dark:bg-white/5 border border-black/8 dark:border-white/10">
              <Row class="w-full items-center">
                <Column class="gap-0.5">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[13px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                  >
                    Vim / Leap Navigation Mode
                  </Text>
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] text-[#5a5c60] dark:text-[#989fae]"
                  >
                    Press Esc to enter Normal mode, 1-9 to leap rows, A-G for
                    footer actions, i to type
                  </Text>
                </Column>
                <Spacer />
                <Switch
                  checked={model.vim_mode}
                  onToggle={actions.toggleVimMode}
                />
              </Row>
            </Container>

            <Container class="w-full p-4 rounded-xl bg-white/75 dark:bg-white/5 border border-black/8 dark:border-white/10">
              <Column class="gap-1.5">
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                >
                  About This WebAssembly Preview (Draki v0.3.0)
                </Text>
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] text-[#5a5c60] dark:text-[#989fae]"
                >
                  Compiled ahead-of-time from Draki v0.3.0 TSX + pure-Rust
                  engines (nucleo-matcher, numbat, crown, qrcode, embedded
                  pinyin.bin) to wasm32-unknown-unknown using GPUI 0.3
                  WebGPU/WebGL2.
                </Text>
              </Column>
            </Container>
          </Column>,
          model.settings_tab.eq('plugins').branch(
            <Column class="w-full gap-2">
              {model.plugins.each(plugin => (
                <Container class="w-full px-4 py-2.5 rounded-xl bg-white/75 dark:bg-white/5 border border-black/8 dark:border-white/10">
                  <Row class="w-full items-center gap-3">
                    <Column class="w-[560px] gap-0.5 overflow-hidden">
                      <Row class="items-center gap-2">
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                        >
                          {plugin.name}
                        </Text>
                        <Container class="px-1.5 py-0.5 rounded bg-[#2b8cff]/15">
                          <Text
                            style={{ fontFamily: geistMono }}
                            class="text-[10px] font-medium text-[#2b8cff]"
                          >
                            {plugin.trigger}
                          </Text>
                        </Container>
                        <Text
                          style={{ fontFamily: geistMono }}
                          class="text-[10px] text-[#6b7280] dark:text-[#8c93a6]"
                        >
                          {plugin.category}
                        </Text>
                      </Row>
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[11px] text-[#5a5c60] dark:text-[#989fae]"
                      >
                        {plugin.description}
                      </Text>
                    </Column>
                    <Spacer />
                    <Switch
                      checked={plugin.enabled}
                      onToggle={actions.togglePlugin(plugin.id)}
                    />
                  </Row>
                </Container>
              ))}
            </Column>,
            model.settings_tab.eq('shortcuts').branch(
              <Column class="w-full gap-2.5">
                <Container class="w-full p-4 rounded-xl bg-white/75 dark:bg-white/5 border border-black/8 dark:border-white/10">
                  <Column class="gap-2">
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                    >
                      Keyboard Flow &amp; Vim Leap
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                    >
                      ArrowUp / ArrowDown Move selection &amp; update live split
                      preview
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                    >
                      Enter Activate item, enter plugin, or toggle control
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                    >
                      Cmd+, / Ctrl+, Toggle Spark Settings from anywhere
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                    >
                      Esc Enter Vim NORMAL mode (disables query input)
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                    >
                      1 .. 9 (NORMAL) Leap directly to visible row 1..9
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                    >
                      A S D F G (NORMAL) Trigger footer action slots 1..5
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                    >
                      Alt+1 .. Alt+5 Run footer action slots from any mode
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                    >
                      i / / (NORMAL) Return to INSERT mode and focus search box
                    </Text>
                  </Column>
                </Container>
              </Column>,
              <Column class="w-full gap-3">
                <Container class="w-full p-4 rounded-xl bg-white/75 dark:bg-white/5 border border-black/8 dark:border-white/10">
                  <Column class="gap-1.5">
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                    >
                      Unified Offline Help Guides (/settings/help)
                    </Text>
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] text-[#5a5c60] dark:text-[#989fae]"
                    >
                      Desktop Spark compiles 45 bilingual MDX guides directly
                      into native GPUI under Settings -&gt; Help (/settings/help)
                      covering every core capability and all 37 sandboxed
                      wasm32-wasip2 plugins.
                    </Text>
                  </Column>
                </Container>
                <Container class="w-full p-4 rounded-xl bg-white/75 dark:bg-white/5 border border-black/8 dark:border-white/10">
                  <Column class="gap-1.5">
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                    >
                      3-OS Desktop Parity (macOS · Windows 10/11 · Linux GNOME)
                    </Text>
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] text-[#5a5c60] dark:text-[#989fae]"
                    >
                      Native 64x64 icons, Finder / Explorer / GNOME Files &amp;
                      terminal CWD context, Keychain / Credential Manager /
                      GNOME Keyring secrets, Launch at Login (--hidden), and
                      updater-plus cached-baseline differential updates.
                    </Text>
                  </Column>
                </Container>
              </Column>,
            ),
          ),
        )}
      </ScrollArea>

      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
      <Row class="w-full px-5 py-2.5 items-center">
        <Text
          style={{ fontFamily: geistMono }}
          class="text-[11px] text-[#5a5c60] dark:text-[#989fae]"
        >
          {model.toast}
        </Text>
        <Spacer />
        <Button onClick={actions.toggleSettings} class={FOOTER_CHIP}>
          <Text
            style={{ fontFamily: geist }}
            class="text-[11px] font-medium text-[#111318] dark:text-[#f4f5f8]"
          >
            Done
          </Text>
        </Button>
      </Row>
    </Column>
  );
}
