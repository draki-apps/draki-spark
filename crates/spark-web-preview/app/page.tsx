import {
  Button,
  batch,
  blur,
  Column,
  Container,
  focus,
  Row,
  ScrollArea,
  Spacer,
  Switch,
  Text,
  useShortcut,
  useTheme,
} from '@draki/core';
import { GpuiGlass } from '@draki/gpui-core';
import { KitInput } from '@draki/gpui-kit';
import { Motion, springs } from '@draki/motion';
import {
  BrowserIcon,
  CalculatorIcon,
  CaretRightIcon,
  CertificateIcon,
  ClipboardTextIcon,
  CodeIcon,
  CubeIcon,
  FileCodeIcon,
  FileTextIcon,
  FileZipIcon,
  FolderIcon,
  GearSixIcon,
  GlobeIcon,
  HashIcon,
  HexagonIcon,
  LinkSimpleIcon,
  MagnifyingGlassIcon,
  MonitorIcon,
  MoonIcon,
  PackageIcon,
  PaletteIcon,
  PlugsConnectedIcon,
  QrCodeIcon,
  ShieldCheckIcon,
  SlidersHorizontalIcon,
  SparkleIcon,
  SunIcon,
  TerminalWindowIcon,
  TextAaIcon,
  XIcon,
} from '@phosphor-icons/react/ssr';
import { actions, type DisplayRowExpr, model } from './.draki/page.gen';
import { geist, geistMono } from './fonts';

const CTX_PILL =
  'px-2.5 py-1 rounded-lg border border-black/10 dark:border-white/10 bg-white/60 dark:bg-white/6 hover:bg-white/90 dark:hover:bg-white/12 data-[active]:bg-[#2b8cff] data-[active]:border-[#2b8cff]';

const PRESET_CHIP =
  'px-2 py-1 rounded-md border border-black/10 dark:border-white/10 bg-white/55 dark:bg-white/6 hover:bg-white/85 dark:hover:bg-white/14';

const ROW_CLS =
  'w-full px-2.5 py-2 rounded-xl border border-transparent bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/6 data-[active]:bg-[#006cec]/12 data-[active]:border-[#006cec]/25 dark:data-[active]:bg-[#2b8cff]/18 dark:data-[active]:border-[#5ca9ff]/30';

const ICON_TILE =
  'w-8 h-8 items-center content-center overflow-hidden rounded-lg bg-white/80 dark:bg-white/8 border border-black/8 dark:border-white/10';

const CHOICE_BTN =
  'px-2 py-0.5 rounded-md border border-black/10 dark:border-white/12 bg-white/70 dark:bg-white/8 hover:bg-white dark:hover:bg-white/14 data-[active]:bg-[#2b8cff] data-[active]:border-[#2b8cff]';

const FOOTER_CHIP =
  'px-2 py-1 rounded-lg border border-black/10 dark:border-white/12 bg-white/65 dark:bg-white/8 hover:bg-white dark:hover:bg-white/14';

const SEG_TAB =
  'px-3 py-1.5 rounded-lg border border-transparent bg-transparent hover:bg-black/5 dark:hover:bg-white/8 data-[active]:bg-[#2b8cff]/18 data-[active]:border-[#2b8cff]/35';

function RowIcon(row: DisplayRowExpr) {
  return row.swatch_hex
    .isEmpty()
    .not()
    .branch(
      <Container
        class="w-8 h-8 rounded-lg border border-black/15 dark:border-white/20"
        style={{ backgroundColor: row.swatch_hex }}
      />,
      <Container class={ICON_TILE}>
        {row.icon_key
          .eq('folder')
          .branch(
            <FolderIcon className="size-4 text-[#f59e0b]" />,
            row.icon_key
              .eq('file-code')
              .branch(
                <FileCodeIcon className="size-4 text-[#38bdf8]" />,
                row.icon_key
                  .eq('file-text')
                  .branch(
                    <FileTextIcon className="size-4 text-[#94a3b8]" />,
                    row.icon_key
                      .eq('archive')
                      .branch(
                        <FileZipIcon className="size-4 text-[#f97316]" />,
                        row.icon_key
                          .eq('calculator')
                          .branch(
                            <CalculatorIcon className="size-4 text-[#2b8cff]" />,
                            row.icon_key
                              .eq('hash')
                              .branch(
                                <HashIcon className="size-4 text-[#a78bfa]" />,
                                row.icon_key
                                  .eq('palette')
                                  .branch(
                                    <PaletteIcon className="size-4 text-[#ec4899]" />,
                                    row.icon_key
                                      .eq('text-aa')
                                      .branch(
                                        <TextAaIcon className="size-4 text-[#06b6d4]" />,
                                        row.icon_key
                                          .eq('qrcode')
                                          .branch(
                                            <QrCodeIcon className="size-4 text-[#e2e8f0]" />,
                                            row.icon_key
                                              .eq('browser')
                                              .branch(
                                                <BrowserIcon className="size-4 text-[#38bdf8]" />,
                                                row.icon_key
                                                  .eq('link')
                                                  .branch(
                                                    <LinkSimpleIcon className="size-4 text-[#34d399]" />,
                                                    row.icon_key
                                                      .eq('shield')
                                                      .branch(
                                                        <ShieldCheckIcon className="size-4 text-[#10b981]" />,
                                                        row.icon_key
                                                          .eq('certificate')
                                                          .branch(
                                                            <CertificateIcon className="size-4 text-[#fbbf24]" />,
                                                            row.icon_key
                                                              .eq('docker')
                                                              .branch(
                                                                <CubeIcon className="size-4 text-[#0ea5e9]" />,
                                                                row.icon_key
                                                                  .eq(
                                                                    'kubernetes',
                                                                  )
                                                                  .branch(
                                                                    <HexagonIcon className="size-4 text-[#3b82f6]" />,
                                                                    row.icon_key
                                                                      .eq(
                                                                        'network',
                                                                      )
                                                                      .branch(
                                                                        <PlugsConnectedIcon className="size-4 text-[#f43f5e]" />,
                                                                        row.icon_key
                                                                          .eq(
                                                                            'terminal',
                                                                          )
                                                                          .branch(
                                                                            <TerminalWindowIcon className="size-4 text-[#22c55e]" />,
                                                                            row.icon_key
                                                                              .eq(
                                                                                'clipboard',
                                                                              )
                                                                              .branch(
                                                                                <ClipboardTextIcon className="size-4 text-[#22c55e]" />,
                                                                                row.icon_key
                                                                                  .eq(
                                                                                    'package',
                                                                                  )
                                                                                  .branch(
                                                                                    <PackageIcon className="size-4 text-[#fb923c]" />,
                                                                                    row.icon_key
                                                                                      .eq(
                                                                                        'moon',
                                                                                      )
                                                                                      .branch(
                                                                                        <MoonIcon className="size-4 text-[#818cf8]" />,
                                                                                        row.icon_key
                                                                                          .eq(
                                                                                            'monitor',
                                                                                          )
                                                                                          .branch(
                                                                                            <MonitorIcon className="size-4 text-[#60a5fa]" />,
                                                                                            row.icon_key
                                                                                              .eq(
                                                                                                'sliders',
                                                                                              )
                                                                                              .branch(
                                                                                                <SlidersHorizontalIcon className="size-4 text-[#2b8cff]" />,
                                                                                                row.icon_key
                                                                                                  .eq(
                                                                                                    'code',
                                                                                                  )
                                                                                                  .branch(
                                                                                                    <CodeIcon className="size-4 text-[#38bdf8]" />,
                                                                                                    row.icon_key
                                                                                                      .eq(
                                                                                                        'gear',
                                                                                                      )
                                                                                                      .branch(
                                                                                                        <GearSixIcon className="size-4 text-[#94a3b8]" />,
                                                                                                        row.icon_key
                                                                                                          .eq(
                                                                                                            'globe',
                                                                                                          )
                                                                                                          .branch(
                                                                                                            <GlobeIcon className="size-4 text-[#60a5fa]" />,
                                                                                                            <SparkleIcon className="size-4 text-[#2b8cff]" />,
                                                                                                          ),
                                                                                                      ),
                                                                                                  ),
                                                                                              ),
                                                                                          ),
                                                                                      ),
                                                                                  ),
                                                                              ),
                                                                          ),
                                                                      ),
                                                                  ),
                                                              ),
                                                          ),
                                                      ),
                                                  ),
                                              ),
                                          ),
                                      ),
                                  ),
                              ),
                          ),
                      ),
                  ),
              ),
          )}
      </Container>,
    );
}

export default function SparkPreviewPage() {
  const theme = useTheme();

  useShortcut('ArrowDown', actions.moveDown, {
    allowInInput: true,
    repeat: true,
  });
  useShortcut('ArrowUp', actions.moveUp, {
    allowInInput: true,
    repeat: true,
  });
  useShortcut('Enter', actions.confirmSelected, { allowInInput: true });
  useShortcut('Alt+1', actions.runFooterSlot('0'), { allowInInput: true });
  useShortcut('Alt+2', actions.runFooterSlot('1'), { allowInInput: true });
  useShortcut('Alt+3', actions.runFooterSlot('2'), { allowInInput: true });
  useShortcut('Alt+4', actions.runFooterSlot('3'), { allowInInput: true });
  useShortcut('Alt+5', actions.runFooterSlot('4'), { allowInInput: true });

  useShortcut('Escape', batch(actions.enterNormal, blur()), {
    allowInInput: true,
    when: model.vim_mode
      .and(model.vim_normal.not())
      .and(model.show_settings.not()),
  });
  useShortcut('Escape', batch(actions.enterNormal, focus('preview-query')), {
    allowInInput: true,
    when: model.vim_normal.or(model.show_settings),
  });

  useShortcut('i', batch(actions.enterInsert, focus('preview-query')), {
    when: model.vim_normal,
  });
  useShortcut('/', batch(actions.enterInsert, focus('preview-query')), {
    when: model.vim_normal,
  });
  useShortcut('j', actions.moveDown, { when: model.vim_normal });
  useShortcut('k', actions.moveUp, { when: model.vim_normal });
  useShortcut('Space', actions.vimSpace, { when: model.vim_normal });
  useShortcut('1', actions.leapRow('1'), { when: model.vim_normal });
  useShortcut('2', actions.leapRow('2'), { when: model.vim_normal });
  useShortcut('3', actions.leapRow('3'), { when: model.vim_normal });
  useShortcut('4', actions.leapRow('4'), { when: model.vim_normal });
  useShortcut('5', actions.leapRow('5'), { when: model.vim_normal });
  useShortcut('6', actions.leapRow('6'), { when: model.vim_normal });
  useShortcut('7', actions.leapRow('7'), { when: model.vim_normal });
  useShortcut('8', actions.leapRow('8'), { when: model.vim_normal });
  useShortcut('9', actions.leapRow('9'), { when: model.vim_normal });
  useShortcut('a', actions.vimFooterLetter('0'), { when: model.vim_normal });
  useShortcut('s', actions.vimFooterLetter('1'), { when: model.vim_normal });
  useShortcut('d', actions.vimFooterLetter('2'), { when: model.vim_normal });
  useShortcut('f', actions.vimFooterLetter('3'), { when: model.vim_normal });
  useShortcut('g', actions.vimFooterLetter('4'), { when: model.vim_normal });

  return (
    <Container class="w-full h-full bg-[#e9edf5] dark:bg-[#090b10] p-4">
      <Column class="w-full h-full items-center gap-3">
        {/* Interactive Context & Quick-Try Bar */}
        <Container class="w-[820px] px-3 py-2 rounded-2xl bg-white/75 dark:bg-[#12151f]/90 border border-black/8 dark:border-white/10">
          <Column class="w-full gap-2">
            <Row class="w-full items-center gap-1.5">
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-semibold text-[#5a5c60] dark:text-[#8c93a6]"
              >
                CONTEXT
              </Text>
              <Button
                data-active={model.context_app.eq('finder')}
                onClick={actions.setContext('finder')}
                class={CTX_PILL}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
                >
                  Finder
                </Text>
              </Button>
              <Button
                data-active={model.context_app.eq('browser')}
                onClick={actions.setContext('browser')}
                class={CTX_PILL}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
                >
                  Browser
                </Text>
              </Button>
              <Button
                data-active={model.context_app.eq('terminal')}
                onClick={actions.setContext('terminal')}
                class={CTX_PILL}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
                >
                  Terminal
                </Text>
              </Button>
              <Button
                data-active={model.context_app.eq('editor')}
                onClick={actions.setContext('editor')}
                class={CTX_PILL}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
                >
                  VS Code
                </Text>
              </Button>

              <Spacer />

              {model.dark_mode.branch(
                <Button
                  onClick={batch(actions.toggleTheme, theme.set('light'))}
                  class={PRESET_CHIP}
                >
                  <Row class="items-center gap-1.5">
                    <SunIcon className="size-3.5 text-[#f59e0b]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                    >
                      Light
                    </Text>
                  </Row>
                </Button>,
                <Button
                  onClick={batch(actions.toggleTheme, theme.set('dark'))}
                  class={PRESET_CHIP}
                >
                  <Row class="items-center gap-1.5">
                    <MoonIcon className="size-3.5 text-[#6366f1]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                    >
                      Dark
                    </Text>
                  </Row>
                </Button>,
              )}

              <Button onClick={actions.toggleSettings} class={PRESET_CHIP}>
                <Row class="items-center gap-1.5">
                  <GearSixIcon className="size-3.5 text-[#2b8cff]" />
                  {model.show_settings.branch(
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                    >
                      Back
                    </Text>,
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                    >
                      Settings
                    </Text>,
                  )}
                </Row>
              </Button>
            </Row>

            <Row class="w-full items-center gap-1.5">
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-semibold text-[#5a5c60] dark:text-[#8c93a6]"
              >
                TRY
              </Text>
              <Button
                onClick={actions.runPreset('100 km to miles')}
                class={PRESET_CHIP}
              >
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  100 km to mi
                </Text>
              </Button>
              <Button
                onClick={actions.runPreset('#2b8cff')}
                class={PRESET_CHIP}
              >
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  #2b8cff
                </Text>
              </Button>
              <Button
                onClick={actions.runPreset('hash spark')}
                class={PRESET_CHIP}
              >
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  hash spark
                </Text>
              </Button>
              <Button
                onClick={actions.runPreset('~/projects/spark/')}
                class={PRESET_CHIP}
              >
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  ~/projects/spark/
                </Text>
              </Button>
              <Button onClick={actions.runPreset('sys ')} class={PRESET_CHIP}>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  sys
                </Text>
              </Button>
              <Button onClick={actions.runPreset('tab ')} class={PRESET_CHIP}>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  tab
                </Text>
              </Button>
              <Button onClick={actions.runPreset('otp ')} class={PRESET_CHIP}>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  otp
                </Text>
              </Button>
              <Button onClick={actions.runPreset('qr ')} class={PRESET_CHIP}>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  qr
                </Text>
              </Button>
              <Button onClick={actions.runPreset('jwt ')} class={PRESET_CHIP}>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  jwt
                </Text>
              </Button>
              <Button onClick={actions.runPreset('dk ')} class={PRESET_CHIP}>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  dk
                </Text>
              </Button>
              <Button onClick={actions.runPreset('wx')} class={PRESET_CHIP}>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
                >
                  wx (pinyin)
                </Text>
              </Button>
            </Row>
          </Column>
        </Container>

        {/* Main Floating Liquid Glass Spark Window */}
        <GpuiGlass class="w-[820px] h-[512px] rounded-[22px] bg-[#f7f8fa]/88 dark:bg-[#0e1118]/92 border border-white/70 dark:border-white/14 shadow-2xl overflow-hidden">
          {model.show_settings.branch(
            /* Settings View */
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
                            Switch the live GPUI WebAssembly renderer between
                            Dark and Light themes
                          </Text>
                        </Column>
                        <Spacer />
                        {model.dark_mode.branch(
                          <Switch
                            checked={model.dark_mode}
                            onToggle={batch(
                              actions.toggleTheme,
                              theme.set('light'),
                            )}
                          />,
                          <Switch
                            checked={model.dark_mode}
                            onToggle={batch(
                              actions.toggleTheme,
                              theme.set('dark'),
                            )}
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
                            Press Esc to enter Normal mode, 1-9 to leap rows,
                            A-G for footer actions, i to type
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
                          About This WebAssembly Preview
                        </Text>
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[11px] text-[#5a5c60] dark:text-[#989fae]"
                        >
                          Compiled ahead-of-time from Draki TSX + pure-Rust
                          engines (nucleo-matcher, numbat, crown, qrcode,
                          embedded pinyin.bin) to wasm32-unknown-unknown using
                          GPUI 0.3 WebGPU/WebGL2.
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
                            ArrowUp / ArrowDown Move selection &amp; update live
                            split preview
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
                            i / / (NORMAL) Return to INSERT mode and focus
                            search box
                          </Text>
                        </Column>
                      </Container>
                    </Column>,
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
            </Column>,

            /* Main Launcher View */
            <Column class="w-full h-full">
              {/* Search Header */}
              <Row class="w-full px-4 py-3 items-center gap-2.5">
                {model.trigger_label
                  .isEmpty()
                  .not()
                  .branch(
                    <Motion
                      initial={{ opacity: 0, scale: 0.92 }}
                      animate={{ opacity: 1, scale: 1 }}
                      transition={springs.snappy}
                    >
                      <Button
                        onClick={actions.clearQuery}
                        class="px-2.5 py-1 rounded-full bg-[#2b8cff]/18 border border-[#2b8cff]/35"
                      >
                        <Row class="items-center gap-1.5">
                          <Text
                            style={{ fontFamily: geist }}
                            class="text-[12px] font-semibold text-[#1d4ed8] dark:text-[#93c5fd]"
                          >
                            {model.trigger_label}
                          </Text>
                          <XIcon className="size-3 text-[#1d4ed8] dark:text-[#93c5fd]" />
                        </Row>
                      </Button>
                    </Motion>,
                    <MagnifyingGlassIcon className="size-4 text-[#6b7280] dark:text-[#9ca3af]" />,
                  )}

                <Container class="w-[500px]">
                  <KitInput
                    id="preview-query"
                    value={model.query}
                    onChange={actions.setQuery}
                    onSubmit={actions.confirmSelected}
                    placeholder={model.placeholder}
                    disabled={model.vim_normal}
                    style={{ fontFamily: geist, fontSize: 15 }}
                    className="w-full bg-transparent border-0"
                  />
                </Container>

                <Spacer />

                {model.vim_mode.branch(
                  model.vim_normal.branch(
                    <Button
                      onClick={batch(
                        actions.enterInsert,
                        focus('preview-query'),
                      )}
                      class="px-2 py-0.5 rounded-md bg-[#f59e0b]/20 border border-[#f59e0b]/40"
                    >
                      <Text
                        style={{ fontFamily: geistMono }}
                        class="text-[10px] font-semibold text-[#b45309] dark:text-[#fcd34d]"
                      >
                        NORMAL
                      </Text>
                    </Button>,
                    <Button
                      onClick={batch(actions.enterNormal, blur())}
                      class="px-2 py-0.5 rounded-md bg-[#10b981]/15 border border-[#10b981]/30"
                    >
                      <Text
                        style={{ fontFamily: geistMono }}
                        class="text-[10px] font-semibold text-[#047857] dark:text-[#6ee7b7]"
                      >
                        INSERT
                      </Text>
                    </Button>,
                  ),
                  <Container />,
                )}

                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[11px] text-[#6b7280] dark:text-[#8c93a6]"
                >
                  {model.result_count_label}
                </Text>

                {model.query
                  .isEmpty()
                  .not()
                  .branch(
                    <Button
                      onClick={actions.clearQuery}
                      class="p-1 rounded-full hover:bg-black/8 dark:hover:bg-white/10"
                    >
                      <XIcon className="size-3.5 text-[#6b7280] dark:text-[#9ca3af]" />
                    </Button>,
                    <Container />,
                  )}
              </Row>

              {/* Flush Split Results + Live Preview Body */}
              <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
              <Row class="w-full h-[412px]">
                {/* Left Results List */}
                <ScrollArea class="w-[366px] h-[412px] p-2">
                  <Column class="w-full gap-1">
                    {model.items.each(row => (
                      <Row class="w-full items-center gap-1">
                        <Button
                          data-active={row.is_selected}
                          onClick={actions.selectById(row.id)}
                          class={ROW_CLS}
                        >
                          <Row class="w-full items-center gap-2.5">
                            {model.vim_normal
                              .and(row.index_label.isEmpty().not())
                              .branch(
                                <Container class="w-5 h-5 items-center content-center rounded bg-[#f59e0b]/22 border border-[#f59e0b]/45">
                                  <Text
                                    style={{ fontFamily: geistMono }}
                                    class="text-[10px] font-bold text-[#b45309] dark:text-[#fde68a]"
                                  >
                                    {row.index_label}
                                  </Text>
                                </Container>,
                                RowIcon(row),
                              )}

                            <Column class="w-[210px] gap-0.5 overflow-hidden">
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[12.5px] font-medium text-[#111318] dark:text-[#f2f4f8]"
                              >
                                {row.title}
                              </Text>
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
                              >
                                {row.subtitle}
                              </Text>
                            </Column>

                            <Spacer />

                            {row.control_kind.isEmpty().branch(
                              <Container class="px-1.5 py-0.5 rounded-md bg-black/5 dark:bg-white/8">
                                <Text
                                  style={{ fontFamily: geistMono }}
                                  class="text-[10px] text-[#4b5563] dark:text-[#b4bccd]"
                                >
                                  {row.badge}
                                </Text>
                              </Container>,
                              <Container />,
                            )}
                          </Row>
                        </Button>

                        {row.control_kind.eq('toggle').branch(
                          <Container class="pr-1">
                            {row.control_key
                              .eq('dark_mode')
                              .branch(
                                row.control_on.branch(
                                  <Switch
                                    checked={row.control_on}
                                    onToggle={batch(
                                      actions.toggleControl(row.control_key),
                                      theme.set('light'),
                                    )}
                                  />,
                                  <Switch
                                    checked={row.control_on}
                                    onToggle={batch(
                                      actions.toggleControl(row.control_key),
                                      theme.set('dark'),
                                    )}
                                  />,
                                ),
                                <Switch
                                  checked={row.control_on}
                                  onToggle={actions.toggleControl(
                                    row.control_key,
                                  )}
                                />,
                              )}
                          </Container>,
                          row.control_kind.eq('choices').branch(
                            <Row class="items-center gap-1 pr-1">
                              <Button
                                data-active={row.control_value.eq(row.choice_a)}
                                onClick={actions.chooseControl(
                                  row.choice_a_payload,
                                )}
                                class={CHOICE_BTN}
                              >
                                <Text
                                  style={{ fontFamily: geistMono }}
                                  class="text-[10px] text-[#111318] dark:text-[#f4f5f8]"
                                >
                                  {row.choice_a}
                                </Text>
                              </Button>
                              <Button
                                data-active={row.control_value.eq(row.choice_b)}
                                onClick={actions.chooseControl(
                                  row.choice_b_payload,
                                )}
                                class={CHOICE_BTN}
                              >
                                <Text
                                  style={{ fontFamily: geistMono }}
                                  class="text-[10px] text-[#111318] dark:text-[#f4f5f8]"
                                >
                                  {row.choice_b}
                                </Text>
                              </Button>
                              <Button
                                data-active={row.control_value.eq(row.choice_c)}
                                onClick={actions.chooseControl(
                                  row.choice_c_payload,
                                )}
                                class={CHOICE_BTN}
                              >
                                <Text
                                  style={{ fontFamily: geistMono }}
                                  class="text-[10px] text-[#111318] dark:text-[#f4f5f8]"
                                >
                                  {row.choice_c}
                                </Text>
                              </Button>
                            </Row>,
                            <Container />,
                          ),
                        )}
                      </Row>
                    ))}
                  </Column>
                </ScrollArea>

                {/* 1px Hairline Divider */}
                <Container class="w-[1px] h-[412px] bg-black/8 dark:bg-white/10" />

                {/* Right Live Preview Pane */}
                <Container class="w-[453px] h-[412px] bg-black/[0.02] dark:bg-white/[0.02]">
                  <Column class="w-full h-full">
                    {model.breadcrumbs
                      .isEmpty()
                      .not()
                      .branch(
                        <Column class="w-full">
                          <Row class="w-full px-4 py-2 items-center gap-1">
                            {model.breadcrumbs.each(crumb => (
                              <Row class="items-center gap-1">
                                <Button
                                  onClick={actions.openBreadcrumb(
                                    crumb.target_query,
                                  )}
                                  class="px-1.5 py-0.5 rounded hover:bg-black/6 dark:hover:bg-white/10"
                                >
                                  <Text
                                    style={{ fontFamily: geistMono }}
                                    class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                                  >
                                    {crumb.label}
                                  </Text>
                                </Button>
                                <CaretRightIcon className="size-3 text-[#9ca3af]" />
                              </Row>
                            ))}
                          </Row>
                          <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />
                        </Column>,
                        <Container />,
                      )}

                    <Row class="w-full px-4 pt-3.5 pb-2.5 items-center gap-3">
                      {model.preview_swatch
                        .isEmpty()
                        .not()
                        .branch(
                          <Container
                            class="w-9 h-9 rounded-xl border border-black/15 dark:border-white/20"
                            style={{ backgroundColor: model.preview_swatch }}
                          />,
                          <Container />,
                        )}
                      <Column class="gap-0.5">
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[13.5px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                        >
                          {model.preview_title}
                        </Text>
                        <Text
                          style={{ fontFamily: geistMono }}
                          class="text-[10.5px] text-[#6b7280] dark:text-[#8c93a6]"
                        >
                          {model.preview_subtitle}
                        </Text>
                      </Column>
                    </Row>
                    <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />

                    <ScrollArea class="w-full h-[300px] p-4">
                      <Text
                        style={{ fontFamily: geistMono }}
                        class="text-[11.5px] text-[#1f2937] dark:text-[#d5dae6]"
                      >
                        {model.preview_body}
                      </Text>
                    </ScrollArea>
                  </Column>
                </Container>
              </Row>

              {/* Footer Action Slots (Alt+1..5 / Vim A S D F G) + Status */}
              <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
              <Row class="w-full px-4 py-2.5 items-center gap-2">
                <Container class="w-[260px] overflow-hidden">
                  <Text
                    style={{ fontFamily: geistMono }}
                    class="text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
                  >
                    {model.toast}
                  </Text>
                </Container>
                <Spacer />
                <Row class="items-center gap-1.5">
                  {model.footer_chips.each(chip => (
                    <Button
                      onClick={actions.runFooterSlot(chip.slot)}
                      class={FOOTER_CHIP}
                    >
                      <Row class="items-center gap-1.5">
                        <Container class="px-1 py-0.5 rounded bg-black/6 dark:bg-white/10">
                          {model.vim_normal.branch(
                            <Text
                              style={{ fontFamily: geistMono }}
                              class="text-[9.5px] font-semibold text-[#374151] dark:text-[#cbd5e1]"
                            >
                              {chip.vim_key}
                            </Text>,
                            <Text
                              style={{ fontFamily: geistMono }}
                              class="text-[9.5px] font-semibold text-[#374151] dark:text-[#cbd5e1]"
                            >
                              {chip.key}
                            </Text>,
                          )}
                        </Container>
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[11px] font-medium text-[#111318] dark:text-[#eceef4]"
                        >
                          {chip.label}
                        </Text>
                      </Row>
                    </Button>
                  ))}
                </Row>
              </Row>
            </Column>,
          )}
        </GpuiGlass>
      </Column>
    </Container>
  );
}
