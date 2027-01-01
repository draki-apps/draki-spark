import {
  Container,
  type DrakiChild,
  type StrExpr,
  type StrInput,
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
import { logoPill, springPill } from './pills';
import {
  DUCK_PILL,
  GITHUB_PILL,
  GOOGLE_PILL,
  INK_ICON,
  TONE_BLUE_PILL,
  TONE_CYAN_PILL,
  TONE_GREEN_PILL,
  TONE_NEUTRAL_PILL,
  TONE_ORANGE_PILL,
  TONE_PINK_PILL,
  TONE_PURPLE_PILL,
  TONE_RED_PILL,
  WIKI_PILL,
  YOUTUBE_PILL,
} from './styles';

type Tx = (english: string, chinese: string) => unknown;
const ICON = `size-3.5 ${INK_ICON}`;

export function TriggerPills({ tx }: { tx: Tx }) {
  const branded = model.trigger_kind
    .eq('google')
    .or(model.trigger_kind.eq('duckduckgo'))
    .or(model.trigger_kind.eq('github'))
    .or(model.trigger_kind.eq('wiki'))
    .or(model.trigger_kind.eq('youtube'));
  return (
    <>
      {springPill(model.trigger_kind.eq('none'), <SearchMark />)}
      {springPill(
        model.trigger_kind.eq('google'),
        logoPill(
          GOOGLE_PILL,
          <SiGoogle className="size-3.5 text-[#4285F4]" />,
          tx('Google', '谷歌'),
        ),
      )}
      {springPill(
        model.trigger_kind.eq('duckduckgo'),
        logoPill(
          DUCK_PILL,
          <Duckduckgo variant="mono" className="size-3.5 text-[#DE5833]" />,
          tx('DuckDuckGo', 'DuckDuckGo'),
        ),
      )}
      {springPill(
        model.trigger_kind.eq('github'),
        logoPill(
          GITHUB_PILL,
          <Github variant="mono" className={ICON} />,
          'GitHub',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('wiki'),
        logoPill(
          WIKI_PILL,
          <Wikipedia variant="mono" className={ICON} />,
          'Wiki',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('youtube'),
        logoPill(
          YOUTUBE_PILL,
          <Youtube variant="mono" className="size-3.5 text-[#FF0033]" />,
          'YouTube',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('none').not().and(branded.not()),
        <DynamicTriggerPill tx={tx} />,
      )}
    </>
  );
}

function SearchMark() {
  return (
    <Container class="p-1.5 rounded-full bg-[#006cec]/10 dark:bg-[#5ca9ff]/14">
      <MagnifyingGlassIcon className="size-4 text-[#005cd4] dark:text-[#66b1ff]" />
    </Container>
  );
}

function DynamicTriggerPill({ tx }: { tx: Tx }) {
  const label = model.trigger_kind
    .eq('files')
    .select(tx('Files', '文件'), model.trigger_label);
  return toneShell(
    model.trigger_tone,
    triggerIcon(model.trigger_icon_key),
    label,
  );
}

function toneShell(tone: StrExpr, icon: DrakiChild, label: StrInput) {
  const at = (name: string, className: string, fallback: DrakiChild) =>
    tone.eq(name).branch(logoPill(className, icon, label), fallback);
  // biome-ignore format: tone chain is one expression so the pill file stays readable
  return at('blue', TONE_BLUE_PILL, at('orange', TONE_ORANGE_PILL, at('green', TONE_GREEN_PILL, at('purple', TONE_PURPLE_PILL, at('pink', TONE_PINK_PILL, at('red', TONE_RED_PILL, at('cyan', TONE_CYAN_PILL, logoPill(TONE_NEUTRAL_PILL, icon, label))))))));
}

function triggerIcon(iconKey: StrExpr) {
  const pick = (key: string, node: DrakiChild, rest: DrakiChild) =>
    iconKey.eq(key).branch(node, rest);
  // biome-ignore format: icon chain is one expression so every manifest icon stays mapped
  return pick('folder', <FolderOpenIcon className={ICON} />, pick('clipboard', <ClipboardTextIcon className={ICON} />, pick('stack', <StackIcon className={ICON} />, pick('sparkle', <SparkleIcon className={ICON} />, pick('code', <CodeIcon className={ICON} />, pick('palette', <PaletteIcon className={ICON} />, pick('search', <MagnifyingGlassIcon className={ICON} />, pick('globe', <GlobeIcon className={ICON} />, pick('bookmark', <BookmarkSimpleIcon className={ICON} />, pick('key', <KeyIcon className={ICON} />, pick('process', <CpuIcon className={ICON} />, pick('settings', <GearSixIcon className={ICON} />, pick('display', <MonitorIcon className={ICON} />, pick('command', <CommandIcon className={ICON} />, pick('hash', <ShieldCheckIcon className={ICON} />, pick('archive', <FileZipIcon className={ICON} />, pick('network', <PlugsConnectedIcon className={ICON} />, pick('qrcode', <QrCodeIcon className={ICON} />, pick('package', <PackageIcon className={ICON} />, pick('file', <FileIcon className={ICON} />, pick('image', <ImageIcon className={ICON} />, pick('scan', <ScanIcon className={ICON} />, pick('snippet', <TextAaIcon className={ICON} />, pick('terminal', <TerminalWindowIcon className={ICON} />, <PlugIcon className={ICON} />))))))))))))))))))))))));
}
