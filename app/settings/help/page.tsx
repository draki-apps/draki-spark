import {
  Button,
  Column,
  Container,
  Row,
  ScrollArea,
  Text,
  useShortcut,
  useWindowTitle,
} from '@draki/core';
import { ArrowLeftIcon } from '@phosphor-icons/react/dist/ssr/ArrowLeft';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import { ALL_HELP_DOCS } from '../../../ui/help/registry';
import { HelpDocGroup } from '../../../ui/settings/help-doc-view';
import { SettingsSidebar } from '../../../ui/settings/sidebar';
import { INK } from '../../../ui/settings/styles';
import { geist } from '../../fonts.ts';
import { createSparkI18n, SparkI18nProvider } from '../../i18n.ts';
import { actions, model } from './.draki/page.gen';

export default function SettingsHelpPage() {
  useWindowTitle('Spark Settings');
  const { t, pick } = createSparkI18n(model.effective_locale);

  useShortcut('Escape', actions.goBack, {
    allowInInput: true,
    repeat: true,
  });
  useShortcut('CmdOrCtrl+W', actions.closeSettings, { allowInInput: true });

  return (
    <SparkI18nProvider locale={model.effective_locale}>
      <Container
        data-testid="spark-settings-overlay"
        style={{ fontFamily: geist }}
        class="w-full h-full rounded-[18px] overflow-hidden bg-[#f8f9fb]/96 dark:bg-[#121418]/96 border border-[#151618]/12 dark:border-white/14 shadow-2xl"
      >
        <Row class="w-full h-full">
          <SettingsSidebar
            isTabActive={() => false}
            onSelectTab={tab => actions.openTab(tab)}
            onOpenHelp={actions.openIndex}
            inHelp={true}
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
                <Button
                  data-testid="spark-help-back-btn"
                  class="shrink-0 px-2.5 py-1 rounded-lg bg-[#e6ecf0] hover:bg-[#dce4ea] dark:bg-white/8 dark:hover:bg-white/14"
                  onClick={actions.goBack}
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
                <Text
                  data-testid="spark-settings-header-title"
                  style={{ fontFamily: geist }}
                  class="flex-1 min-w-0 truncate text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {pick({
                    en: model.help_title_en,
                    'zh-CN': model.help_title_zh,
                  })}
                </Text>
                <Button
                  data-testid="spark-help-index-btn"
                  class="shrink-0 px-2.5 py-1 rounded-lg bg-[#e6ecf0] hover:bg-[#dce4ea] dark:bg-white/8 dark:hover:bg-white/14"
                  onClick={actions.openIndex}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                  >
                    {t('settings.nav.allGuides')}
                  </Text>
                </Button>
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
                <HelpDocGroup docs={ALL_HELP_DOCS} />
              </Column>
            </ScrollArea>
          </Column>
        </Row>
      </Container>
    </SparkI18nProvider>
  );
}
