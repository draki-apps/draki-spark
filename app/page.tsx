import { Button, Column, Stack, useWindowTitle } from '@draki/core';
import { GpuiGlass } from '@draki/gpui-core';
import { useI18n } from '@draki/i18n';
import { Motion, springs } from '@draki/motion';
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

  const pluginLabel = model.trigger_label
    .isEmpty()
    .select('Plugin', model.trigger_label);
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
  const knownTrigger = model.trigger_kind
    .eq('none')
    .or(model.trigger_kind.eq('google'))
    .or(model.trigger_kind.eq('duckduckgo'))
    .or(model.trigger_kind.eq('github'))
    .or(model.trigger_kind.eq('wiki'))
    .or(model.trigger_kind.eq('youtube'))
    .or(model.trigger_kind.eq('files'))
    .or(model.trigger_kind.eq('clipboard'))
    .or(model.trigger_kind.eq('ai'))
    .or(model.trigger_kind.eq('emoji'))
    .or(model.trigger_kind.eq('devtools'))
    .or(model.trigger_kind.eq('case'))
    .or(model.trigger_kind.eq('color'))
    .or(model.trigger_kind.eq('rg'))
    .or(model.trigger_kind.eq('translate'))
    .or(model.trigger_kind.eq('bookmarks'))
    .or(model.trigger_kind.eq('history'))
    .or(model.trigger_kind.eq('bitwarden'))
    .or(model.trigger_kind.eq('tailscale'))
    .or(model.trigger_kind.eq('kill'))
    .or(model.trigger_kind.eq('snippets'))
    .or(model.trigger_kind.eq('code'))
    .or(model.trigger_kind.eq('system'))
    .or(model.trigger_kind.eq('quicklink'))
    .or(model.trigger_kind.eq('windows'))
    .or(model.trigger_kind.eq('menu'))
    .or(model.trigger_kind.eq('window'))
    .or(model.trigger_kind.eq('buffer'))
    .or(model.trigger_kind.eq('hash'))
    .or(model.trigger_kind.eq('archive'))
    .or(model.trigger_kind.eq('top'))
    .or(model.trigger_kind.eq('port'))
    .or(model.trigger_kind.eq('tabs'))
    .or(model.trigger_kind.eq('qr'))
    .or(model.trigger_kind.eq('docker'))
    .or(model.trigger_kind.eq('k8s'))
    .or(model.trigger_kind.eq('ssh'))
    .or(model.trigger_kind.eq('crates'))
    .or(model.trigger_kind.eq('npm'))
    .or(model.trigger_kind.eq('clip'))
    .or(model.trigger_kind.eq('otp'))
    .or(model.trigger_kind.eq('jwt'))
    .or(model.trigger_kind.eq('image'))
    .or(model.trigger_kind.eq('pdf'))
    .or(model.trigger_kind.eq('ocr'))
    .or(model.trigger_kind.eq('plugin'));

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
              <LauncherQueryBar
                tx={tx}
                pluginLabel={pluginLabel}
                knownTrigger={knownTrigger}
              />
              <LauncherResults
                tx={tx}
                i18n={i18n}
                backgroundScrollEnabled={backgroundScrollEnabled}
                showSplitPreview={showSplitPreview}
                showRichPreview={showRichPreview}
              />
            </Column>
          </GpuiGlass>
        </Motion>
      </Button>
      <LauncherOverlays tx={tx} />
    </Stack>
  );
}
