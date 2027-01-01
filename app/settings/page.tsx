import {
  type BoolExpr,
  Button,
  Column,
  Container,
  Row,
  ScrollArea,
  Show,
  Text,
  useShortcut,
  useTheme,
  useUiState,
  useWindowTitle,
} from '@draki/core';
import { useI18n } from '@draki/i18n';
import { ArrowLeftIcon, XIcon } from '@phosphor-icons/react/ssr';
import { GeneralPanel } from '../../ui/settings/general-panel';
import { HelpPanel } from '../../ui/settings/help-panel';
import { HotkeysPanel } from '../../ui/settings/hotkeys-panel';
import { MarksPanel } from '../../ui/settings/marks-panel';
import { PermissionsPanel } from '../../ui/settings/permissions-panel';
import { PluginsPanel } from '../../ui/settings/plugins-panel';
import { QuicklinksPanel } from '../../ui/settings/quicklinks-panel';
import { SettingsSidebar } from '../../ui/settings/sidebar';
import { SnippetsPanel } from '../../ui/settings/snippets-panel';
import { INK } from '../../ui/settings/styles';
import { SyncPanel } from '../../ui/settings/sync-panel';
import { geist } from '../fonts.ts';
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
  const settingsTab = model.active_tab;
  const [pluginFilter, setPluginFilter] = useUiState('all', 'pluginFilter');
  const [tokenDraft, setTokenDraft] = useUiState('', 'githubToken');
  const inHelp = model.help_topic.isEmpty().not();

  useShortcut('Escape', actions.handleEscape, { allowInInput: true });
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
        <SettingsSidebar
          tx={tx}
          productTitle={i18n.t('settings.product')}
          isTabActive={tab => inHelp.not().and(settingsTab.eq(tab))}
          onSelectTab={tab => actions.selectTab(tab)}
          onOpenHelp={actions.openHelp('index')}
          inHelp={inHelp}
          counts={{
            plugins: model.plugin_count,
            snippets: model.snippet_count,
            quicklinks: model.quicklink_count,
            marks: model.mark_count,
          }}
        />
        <Container class="w-px shrink-0 h-full bg-[#aab3b9]/70 dark:bg-white/12" />
        <Column class="flex-1 min-w-0 h-full">
          <Container
            windowDrag
            class="w-full h-[56px] shrink-0 px-6 border-b border-[#151618]/8 dark:border-white/8"
          >
            <Row class="w-full h-full gap-2.5 items-center">
              <Show when={inHelp}>
                <Button
                  data-testid="spark-help-back-btn"
                  class="shrink-0 px-2.5 py-1 rounded-lg bg-[#e6ecf0] hover:bg-[#dce4ea] dark:bg-white/8 dark:hover:bg-white/14"
                  onClick={actions.closeHelp}
                >
                  <Row class="gap-1.5 items-center">
                    <ArrowLeftIcon className={`size-3.5 ${INK}`} />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                    >
                      {tx('Back', '返回')}
                    </Text>
                  </Row>
                </Button>
              </Show>
              <Text
                data-testid="spark-settings-header-title"
                style={{ fontFamily: geist }}
                class="flex-1 min-w-0 truncate text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
              >
                {inHelp.select(
                  zh.select(model.help_title_zh, model.help_title_en),
                  settingsTab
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
                    ),
                )}
              </Text>
              <Show when={inHelp.and(model.help_topic.eq('index').not())}>
                <Button
                  data-testid="spark-help-index-btn"
                  class="shrink-0 px-2.5 py-1 rounded-lg bg-[#e6ecf0] hover:bg-[#dce4ea] dark:bg-white/8 dark:hover:bg-white/14"
                  onClick={actions.openHelp('index')}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                  >
                    {tx('All Guides', '全部文档')}
                  </Text>
                </Button>
              </Show>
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
              <Show when={inHelp.not().and(settingsTab.eq('general'))}>
                <GeneralPanel tx={tx} theme={theme} i18n={i18n} />
              </Show>
              <Show when={inHelp.not().and(settingsTab.eq('hotkeys'))}>
                <HotkeysPanel tx={tx} />
              </Show>
              <Show when={inHelp.not().and(settingsTab.eq('plugins'))}>
                <PluginsPanel
                  tx={tx}
                  pluginFilter={pluginFilter}
                  setPluginFilter={setPluginFilter}
                  tokenDraft={tokenDraft}
                  setTokenDraft={setTokenDraft}
                  pluginMatches={pluginMatches}
                />
              </Show>
              <Show when={inHelp.not().and(settingsTab.eq('permissions'))}>
                <PermissionsPanel tx={tx} />
              </Show>
              <Show when={inHelp.not().and(settingsTab.eq('snippets'))}>
                <SnippetsPanel tx={tx} />
              </Show>
              <Show when={inHelp.not().and(settingsTab.eq('quicklinks'))}>
                <QuicklinksPanel tx={tx} />
              </Show>
              <Show when={inHelp.not().and(settingsTab.eq('marks'))}>
                <MarksPanel tx={tx} />
              </Show>
              <Show when={inHelp.not().and(settingsTab.eq('sync'))}>
                <SyncPanel tx={tx} />
              </Show>
              <Show when={inHelp}>
                <HelpPanel tx={tx} />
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
