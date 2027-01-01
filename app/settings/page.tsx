import {
  type BoolExpr,
  Button,
  Column,
  Container,
  Row,
  ScrollArea,
  Show,
  Spacer,
  Text,
  useShortcut,
  useTheme,
  useUiState,
  useWindowTitle,
} from '@draki/core';
import { useI18n } from '@draki/i18n';
import {
  BookmarkSimpleIcon,
  CloudArrowUpIcon,
  CodeIcon,
  KeyboardIcon,
  LightningIcon,
  LinkSimpleIcon,
  PlugIcon,
  ShieldCheckIcon,
  SlidersHorizontalIcon,
  XIcon,
} from '@phosphor-icons/react/ssr';
import { GeneralPanel } from '../../ui/settings/general-panel';
import { HotkeysPanel } from '../../ui/settings/hotkeys-panel';
import { MarksPanel } from '../../ui/settings/marks-panel';
import { PermissionsPanel } from '../../ui/settings/permissions-panel';
import { PluginsPanel } from '../../ui/settings/plugins-panel';
import { QuicklinksPanel } from '../../ui/settings/quicklinks-panel';
import { SnippetsPanel } from '../../ui/settings/snippets-panel';
import { INK, NAV_ITEM } from '../../ui/settings/styles';
import { SyncPanel } from '../../ui/settings/sync-panel';
import { geist, geistMono } from '../fonts.ts';
import { SPARK_CATALOG } from '../i18n.ts';
import { actions, model } from './.draki/page.gen';

export default function SettingsPage() {
  useWindowTitle('Spark Settings');
  const theme = useTheme();
  const i18n = useI18n(SPARK_CATALOG, {
    defaultLocale: 'en',
    stateName: 'locale',
  });
  const zh = model.effective_locale.eq('zh-CN');
  const tx = (english: string, chinese: string) => zh.select(chinese, english);
  const [settingsTab, setSettingsTab] = useUiState('general', 'settingsTab');
  const [pluginFilter, setPluginFilter] = useUiState('all', 'pluginFilter');
  const [tokenDraft, setTokenDraft] = useUiState('', 'githubToken');

  useShortcut('Escape', actions.closeSettings, { allowInInput: true });
  useShortcut('CmdOrCtrl+W', actions.closeSettings, { allowInInput: true });

  const pluginMatches = (category: {
    toLower: () => { eq: (value: string) => BoolExpr };
  }) =>
    pluginFilter
      .eq('all')
      .or(pluginFilter.eq('core').and(category.toLower().eq('core')))
      .or(pluginFilter.eq('wasm').and(category.toLower().eq('wasm')));

  return (
    <Container
      data-testid="spark-settings-overlay"
      style={{ fontFamily: geist }}
      class="w-full h-full rounded-[18px] overflow-hidden bg-[#f8f9fb]/96 dark:bg-[#121418]/96 border border-[#151618]/12 dark:border-white/14 shadow-2xl"
    >
      <Row class="w-full h-full">
        <Container class="w-[184px] shrink-0 h-full bg-[#f1f4f7] dark:bg-[#0c0f10]">
          <Column class="w-full h-full px-3 py-4">
            <Column class="w-full gap-5">
              <Row class="w-full gap-2.5 px-1.5 items-center">
                <Container class="w-7 h-7 rounded-lg bg-[#0059c5] items-center content-center">
                  <LightningIcon weight="fill" className="size-4 text-white" />
                </Container>
                <Column class="gap-0.5">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[13px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                  >
                    {i18n.t('settings.product')}
                  </Text>
                  <Text
                    data-testid="spark-settings-title"
                    style={{ fontFamily: geist }}
                    class="text-[11px] text-[#586065] dark:text-[#9b9d9f]"
                  >
                    Settings
                  </Text>
                </Column>
              </Row>
              <Column class="w-full gap-1">
                <Button
                  data-testid="spark-tab-general"
                  data-active={settingsTab.eq('general')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('general')}
                >
                  <Row class="w-full items-center gap-2">
                    <SlidersHorizontalIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('General', '通用')}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-hotkeys"
                  data-active={settingsTab.eq('hotkeys')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('hotkeys')}
                >
                  <Row class="w-full items-center gap-2">
                    <KeyboardIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Hotkeys', '快捷键')}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-plugins"
                  data-active={settingsTab.eq('plugins')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('plugins')}
                >
                  <Row class="w-full items-center gap-2">
                    <PlugIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Plugins', '插件')}
                    </Text>
                    <Spacer />
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#586065]"
                    >
                      {model.plugin_count}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-permissions"
                  data-active={settingsTab.eq('permissions')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('permissions')}
                >
                  <Row class="w-full items-center gap-2">
                    <ShieldCheckIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Permissions', '权限')}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-snippets"
                  data-active={settingsTab.eq('snippets')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('snippets')}
                >
                  <Row class="w-full items-center gap-2">
                    <CodeIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Snippets', '片段')}
                    </Text>
                    <Spacer />
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#586065]"
                    >
                      {model.snippet_count}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-quicklinks"
                  data-active={settingsTab.eq('quicklinks')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('quicklinks')}
                >
                  <Row class="w-full items-center gap-2">
                    <LinkSimpleIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Quicklinks', '快速链接')}
                    </Text>
                    <Spacer />
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#586065]"
                    >
                      {model.quicklink_count}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-marks"
                  data-active={settingsTab.eq('marks')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('marks')}
                >
                  <Row class="w-full items-center gap-2">
                    <BookmarkSimpleIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Marks', '标记')}
                    </Text>
                    <Spacer />
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#586065]"
                    >
                      {model.mark_count}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-sync"
                  data-active={settingsTab.eq('sync')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('sync')}
                >
                  <Row class="w-full items-center gap-2">
                    <CloudArrowUpIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Sync', '同步')}
                    </Text>
                  </Row>
                </Button>
              </Column>
            </Column>
            <Spacer />
            <Text
              style={{ fontFamily: geist }}
              class="text-[10px] text-[#586065] dark:text-[#9b9d9f]"
            >
              {tx('Auto-saved · Esc', '已自动保存 · Esc')}
            </Text>
          </Column>
        </Container>
        <Container class="w-px shrink-0 h-full bg-[#aab3b9]/70 dark:bg-white/12" />
        <Column class="flex-1 min-w-0 h-full">
          <Container
            windowDrag
            class="w-full h-[56px] shrink-0 px-6 border-b border-[#151618]/8 dark:border-white/8"
          >
            <Row class="w-full h-full gap-3 items-center">
              <Text
                style={{ fontFamily: geist }}
                class="flex-1 min-w-0 truncate text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
              >
                {settingsTab
                  .eq('general')
                  .select(
                    tx('General', '通用'),
                    settingsTab
                      .eq('hotkeys')
                      .select(
                        tx('Hotkeys', '快捷键'),
                        settingsTab
                          .eq('plugins')
                          .select(
                            tx('Plugins', '插件'),
                            settingsTab
                              .eq('permissions')
                              .select(
                                tx('Permissions', '权限'),
                                settingsTab
                                  .eq('snippets')
                                  .select(
                                    tx('Snippets', '片段'),
                                    settingsTab
                                      .eq('quicklinks')
                                      .select(
                                        tx('Quicklinks', '快速链接'),
                                        settingsTab
                                          .eq('marks')
                                          .select(
                                            tx('Marks', '标记'),
                                            tx('Sync', '同步'),
                                          ),
                                      ),
                                  ),
                              ),
                          ),
                      ),
                  )}
              </Text>
              <Button
                class="w-7 h-7 shrink-0 rounded-full bg-[#e2e9ee] dark:bg-white/8"
                onClick={actions.closeSettings}
              >
                <XIcon className={`size-3.5 ${INK}`} />
              </Button>
            </Row>
          </Container>
          <ScrollArea class="w-full flex-1 min-h-0">
            <Column class="w-full px-6 py-5 gap-4">
              <Show when={settingsTab.eq('general')}>
                <GeneralPanel tx={tx} theme={theme} i18n={i18n} />
              </Show>
              <Show when={settingsTab.eq('hotkeys')}>
                <HotkeysPanel tx={tx} />
              </Show>
              <Show when={settingsTab.eq('plugins')}>
                <PluginsPanel
                  tx={tx}
                  pluginFilter={pluginFilter}
                  setPluginFilter={setPluginFilter}
                  tokenDraft={tokenDraft}
                  setTokenDraft={setTokenDraft}
                  pluginMatches={pluginMatches}
                />
              </Show>
              <Show when={settingsTab.eq('permissions')}>
                <PermissionsPanel tx={tx} />
              </Show>
              <Show when={settingsTab.eq('snippets')}>
                <SnippetsPanel tx={tx} />
              </Show>
              <Show when={settingsTab.eq('quicklinks')}>
                <QuicklinksPanel tx={tx} />
              </Show>
              <Show when={settingsTab.eq('marks')}>
                <MarksPanel tx={tx} />
              </Show>
              <Show when={settingsTab.eq('sync')}>
                <SyncPanel tx={tx} />
              </Show>
              {model.status_toast
                .isEmpty()
                .not()
                .branch(
                  <Text
                    data-testid="spark-settings-toast"
                    style={{ fontFamily: geist }}
                    class="text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                  >
                    {model.status_toast}
                  </Text>,
                )}
            </Column>
          </ScrollArea>
        </Column>
      </Row>
    </Container>
  );
}
