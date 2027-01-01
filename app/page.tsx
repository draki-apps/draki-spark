import { Button, Column, Stack, useWindowTitle } from '@draki/core';
import { GpuiGlass } from '@draki/gpui-core';
import { useI18n } from '@draki/i18n';
import { Motion, springs } from '@draki/motion';
import { ActionDrawer } from '../ui/launcher/action-drawer';
import { LauncherOverlays } from '../ui/launcher/overlays';
import { LauncherQueryBar } from '../ui/launcher/query-bar';
import { LauncherResults } from '../ui/launcher/results';
import { useLauncherShortcuts } from '../ui/launcher/shortcuts';
import { GLASS_SHELL } from '../ui/launcher/styles';
import { model } from './.draki/page.gen';
import { geist } from './fonts.ts';
import { SPARK_CATALOG } from './i18n.ts';

export default function SparkPage() {
  useWindowTitle('Spark');
  const i18n = useI18n(SPARK_CATALOG, {
    defaultLocale: 'en',
    stateName: 'locale',
  });
  const zh = model.effective_locale.eq('zh-CN');
  const tx = (english: string, chinese: string) => zh.select(chinese, english);

  const mainLauncherActive = model.show_onboarding
    .or(model.show_snippet_fill)
    .not();

  useLauncherShortcuts(mainLauncherActive);

  const backgroundScrollEnabled = model.show_onboarding.not();
  const showSplitPreview = model.preview_open.and(
    model.selected_path.isEmpty().not().or(model.preview_path.isEmpty().not()),
  );
  const showRichPreview = model.preview_image_path
    .isEmpty()
    .not()
    .and(
      model.preview_kind
        .eq('image')
        .or(model.preview_kind.eq('pdf'))
        .or(model.preview_kind.eq('quicklook'))
        .or(model.preview_kind.eq('video'))
        .or(model.preview_kind.eq('audio')),
    );
  return (
    <Stack class="w-full h-full">
      <Button disabled class="w-full h-full" style={{ fontFamily: geist }}>
        <Motion
          initial={{ opacity: 0, scale: 0.965, y: -10 }}
          animate={{ opacity: 1, scale: 1, y: 0 }}
          transition={springs.snappy}
        >
          <GpuiGlass
            variant="sheet"
            data-testid="spark-shell"
            class={GLASS_SHELL}
          >
            <Column class="w-full h-full">
              <LauncherQueryBar tx={tx} />
              <LauncherResults
                tx={tx}
                i18n={i18n}
                backgroundScrollEnabled={backgroundScrollEnabled}
                showSplitPreview={showSplitPreview}
                showRichPreview={showRichPreview}
              />
              <ActionDrawer />
            </Column>
          </GpuiGlass>
        </Motion>
      </Button>
      <LauncherOverlays tx={tx} />
    </Stack>
  );
}
