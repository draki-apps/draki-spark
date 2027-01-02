import {
  Container,
  type DrakiChild,
  Row,
  type StrExpr,
  Text,
} from '@draki/core';
import {
  BookmarkSimpleIcon,
  ClipboardTextIcon,
  CodeIcon,
  CommandIcon,
  CpuIcon,
  FileIcon,
  FileZipIcon,
  FolderOpenIcon,
  GearSixIcon,
  GlobeIcon,
  ImageIcon,
  KeyIcon,
  MagnifyingGlassIcon,
  MonitorIcon,
  PackageIcon,
  PaletteIcon,
  PlugIcon,
  PlugsConnectedIcon,
  QrCodeIcon,
  ScanIcon,
  ShieldCheckIcon,
  SparkleIcon,
  StackIcon,
  TerminalWindowIcon,
  TextAaIcon,
} from '@phosphor-icons/react/ssr';
import Duckduckgo from '@thesvg/react/duckduckgo';
import Github from '@thesvg/react/github';
import Wikipedia from '@thesvg/react/wikipedia';
import Youtube from '@thesvg/react/youtube';
import { SiGoogle } from 'react-icons/si';
import { model } from '../../app/.draki/page.gen';
import { geist } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { logoPill } from './pills';
import {
  DUCK_PILL,
  GITHUB_PILL,
  GOOGLE_PILL,
  INK_ICON,
  PILL_TEXT,
  TONE_NEUTRAL_PILL,
  WIKI_PILL,
  YOUTUBE_PILL,
} from './styles';

const ICON = `size-3.5 ${INK_ICON}`;

export function TriggerPills() {
  const { t } = useSparkI18n();
  return model.trigger_kind
    .eq('none')
    .branch(
      <SearchMark />,
      model.trigger_kind
        .eq('google')
        .branch(
          logoPill(
            GOOGLE_PILL,
            <SiGoogle className="size-3.5 text-[#4285F4]" />,
            t('triggers.googleLabel'),
          ),
          model.trigger_kind
            .eq('duckduckgo')
            .branch(
              logoPill(
                DUCK_PILL,
                <Duckduckgo
                  variant="mono"
                  className="size-3.5 text-[#DE5833]"
                />,
                t('triggers.ddgLabel'),
              ),
              model.trigger_kind
                .eq('github')
                .branch(
                  logoPill(
                    GITHUB_PILL,
                    <Github variant="mono" className={ICON} />,
                    'GitHub',
                  ),
                  model.trigger_kind
                    .eq('wiki')
                    .branch(
                      logoPill(
                        WIKI_PILL,
                        <Wikipedia variant="mono" className={ICON} />,
                        'Wiki',
                      ),
                      model.trigger_kind
                        .eq('youtube')
                        .branch(
                          logoPill(
                            YOUTUBE_PILL,
                            <Youtube
                              variant="mono"
                              className="size-3.5 text-[#FF0033]"
                            />,
                            'YouTube',
                          ),
                          <DynamicTriggerPill />,
                        ),
                    ),
                ),
            ),
        ),
    );
}

function SearchMark() {
  return (
    <Container class="shrink-0 p-1.5 rounded-full bg-[#006cec]/10 dark:bg-[#5ca9ff]/14">
      <MagnifyingGlassIcon className="size-4 text-[#005cd4] dark:text-[#66b1ff]" />
    </Container>
  );
}

function DynamicTriggerPill() {
  const { t } = useSparkI18n();
  const label = model.trigger_kind
    .eq('files')
    .select(t('triggers.filesLabel'), model.trigger_label);
  return (
    <Container data-testid="spark-trigger-pill" class={TONE_NEUTRAL_PILL}>
      <Row class="gap-1.5 items-center">
        {toneDot(model.trigger_tone)}
        {triggerIcon(model.trigger_icon_key)}
        <Text
          data-testid="spark-trigger-pill-label"
          style={{ fontFamily: geist }}
          class={`${PILL_TEXT} whitespace-nowrap`}
        >
          {label}
        </Text>
      </Row>
    </Container>
  );
}

function toneDot(tone: StrExpr) {
  const dot = (name: string, color: string, rest: DrakiChild) =>
    tone
      .eq(name)
      .branch(<Container class={`w-2 h-2 rounded-full ${color}`} />, rest);
  // biome-ignore format: tone dot chain keeps icon tree emitted once instead of 8x
  return dot('blue', 'bg-[#3B82F6]', dot('orange', 'bg-[#F59E0B]', dot('green', 'bg-[#22C55E]', dot('purple', 'bg-[#8B5CF6]', dot('pink', 'bg-[#EC4899]', dot('red', 'bg-[#EF4444]', dot('cyan', 'bg-[#06B6D4]', <Container class="w-2 h-2 rounded-full bg-[#6B7280]" />)))))));
}

function triggerIcon(iconKey: StrExpr) {
  const pick = (key: string, node: DrakiChild, rest: DrakiChild) =>
    iconKey.eq(key).branch(node, rest);
  // biome-ignore format: icon chain is one expression so every manifest icon stays mapped
  return pick('folder', <FolderOpenIcon className={ICON} />, pick('clipboard', <ClipboardTextIcon className={ICON} />, pick('stack', <StackIcon className={ICON} />, pick('sparkle', <SparkleIcon className={ICON} />, pick('code', <CodeIcon className={ICON} />, pick('palette', <PaletteIcon className={ICON} />, pick('search', <MagnifyingGlassIcon className={ICON} />, pick('globe', <GlobeIcon className={ICON} />, pick('bookmark', <BookmarkSimpleIcon className={ICON} />, pick('key', <KeyIcon className={ICON} />, pick('process', <CpuIcon className={ICON} />, pick('settings', <GearSixIcon className={ICON} />, pick('display', <MonitorIcon className={ICON} />, pick('command', <CommandIcon className={ICON} />, pick('hash', <ShieldCheckIcon className={ICON} />, pick('archive', <FileZipIcon className={ICON} />, pick('network', <PlugsConnectedIcon className={ICON} />, pick('qrcode', <QrCodeIcon className={ICON} />, pick('package', <PackageIcon className={ICON} />, pick('file', <FileIcon className={ICON} />, pick('image', <ImageIcon className={ICON} />, pick('scan', <ScanIcon className={ICON} />, pick('snippet', <TextAaIcon className={ICON} />, pick('terminal', <TerminalWindowIcon className={ICON} />, <PlugIcon className={ICON} />))))))))))))))))))))))));
}
