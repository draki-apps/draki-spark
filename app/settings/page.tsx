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
import { createSparkI18n, SparkI18nProvider } from '../i18n.ts';
import { actions, model } from './.draki/page.gen';

export default function SettingsPage() {
  useWindowTitle('Spark Settings');
  const theme = useTheme();
  const i18n = createSparkI18n(model.effective_locale);
  const { t, pick } = i18n;
  const settingsTab = model.active_tab;
  const [pluginFilter, setPluginFilter] = useUiState('all', 'pluginFilter');
  const [tokenDraft, setTokenDraft] = useUiState('', 'githubToken');
  const inHelp = model.help_topic.isEmpty().not();

  useShortcut('Escape', actions.handleEscape, {
    allowInInput: true,
    repeat: true,
  });
  useShortcut('CmdOrCtrl+W', actions.closeSettings, { allowInInput: true });

  const pluginMatches = (category: {
    toLower: () => { eq: (value: string) => BoolExpr };
  }) =>
    pluginFilter
      .eq('all')
      .or(pluginFilter.eq('core').and(category.toLower().eq('core')))
      .or(pluginFilter.eq('wasm').and(category.toLower().eq('wasm')));

  return (
    <SparkI18nProvider locale={model.effective_locale}>
      <Container
        data-testid="spark-settings-overlay"
        style={{ fontFamily: geist }}
        class="w-full h-full rounded-[18px] overflow-hidden bg-[#f8f9fb]/96 dark:bg-[#121418]/96 border border-[#151618]/12 dark:border-white/14 shadow-2xl"
      >
        <Row class="w-full h-full">
          <SettingsSidebar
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
                        {t('settings.nav.back')}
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
                    pick({
                      en: model.help_title_en,
                      'zh-CN': model.help_title_zh,
                    }),
                    settingsTab
                      .eq('general')
                      .select(
                        t('settings.nav.general'),
                        settingsTab
                          .eq('hotkeys')
                          .select(
                            t('settings.nav.hotkeys'),
                            settingsTab
                              .eq('plugins')
                              .select(
                                t('settings.nav.plugins'),
                                settingsTab
                                  .eq('permissions')
                                  .select(
                                    t('settings.nav.permissions'),
                                    settingsTab
                                      .eq('snippets')
                                      .select(
                                        t('settings.nav.snippets'),
                                        settingsTab
                                          .eq('quicklinks')
                                          .select(
                                            t('settings.nav.quicklinks'),
                                            settingsTab
                                              .eq('marks')
                                              .select(
                                                t('settings.nav.marks'),
                                                t('settings.nav.sync'),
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
                      {t('settings.nav.allGuides')}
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
                  <GeneralPanel theme={theme} />
                </Show>
                <Show when={inHelp.not().and(settingsTab.eq('hotkeys'))}>
                  <HotkeysPanel />
                </Show>
                <Show when={inHelp.not().and(settingsTab.eq('plugins'))}>
                  <PluginsPanel
                    pluginFilter={pluginFilter}
                    setPluginFilter={setPluginFilter}
                    tokenDraft={tokenDraft}
                    setTokenDraft={setTokenDraft}
                    pluginMatches={pluginMatches}
                  />
                </Show>
                <Show when={inHelp.not().and(settingsTab.eq('permissions'))}>
                  <PermissionsPanel />
                </Show>
                <Show when={inHelp.not().and(settingsTab.eq('snippets'))}>
                  <SnippetsPanel />
                </Show>
                <Show when={inHelp.not().and(settingsTab.eq('quicklinks'))}>
                  <QuicklinksPanel />
                </Show>
                <Show when={inHelp.not().and(settingsTab.eq('marks'))}>
                  <MarksPanel />
                </Show>
                <Show when={inHelp.not().and(settingsTab.eq('sync'))}>
                  <SyncPanel />
                </Show>
                <Show when={inHelp}>
                  <HelpPanel />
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
    </SparkI18nProvider>
  );
}
