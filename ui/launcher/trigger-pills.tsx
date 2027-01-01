import type { BoolExpr } from '@draki/core';
import { Container } from '@draki/core';
import {
  BookmarkSimpleIcon,
  ClipboardTextIcon,
  ClockCounterClockwiseIcon,
  CodeIcon,
  CpuIcon,
  FileMagnifyingGlassIcon,
  FolderOpenIcon,
  GearSixIcon,
  GlobeIcon,
  KeyIcon,
  LinkSimpleIcon,
  MagnifyingGlassIcon,
  PaletteIcon,
  SmileyIcon,
  SparkleIcon,
  TerminalWindowIcon,
  TextAaIcon,
  TranslateIcon,
} from '@phosphor-icons/react/ssr';
import Duckduckgo from '@thesvg/react/duckduckgo';
import Github from '@thesvg/react/github';
import Wikipedia from '@thesvg/react/wikipedia';
import Youtube from '@thesvg/react/youtube';
import { SiGoogle } from 'react-icons/si';
import { model } from '../../app/.draki/page.gen';
import { logoPill, springPill } from './pills';
import {
  AI_PILL,
  CASE_PILL,
  CLIP_PILL,
  COLOR_PILL,
  DEV_PILL,
  DUCK_PILL,
  EMOJI_PILL,
  FILES_PILL,
  GITHUB_PILL,
  GOOGLE_PILL,
  GREP_PILL,
  HISTORY_PILL,
  INK_ICON,
  KILL_PILL,
  NET_PILL,
  PLUG_PILL,
  QUICKLINK_PILL,
  TR_PILL,
  VAULT_PILL,
  WIKI_PILL,
  YOUTUBE_PILL,
} from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function TriggerPills({
  tx,
  pluginLabel: _pluginLabel,
  knownTrigger: _knownTrigger,
}: {
  tx: Tx;
  pluginLabel: unknown;
  knownTrigger: BoolExpr;
}) {
  return (
    <>
      {springPill(
        model.trigger_kind.eq('none'),
        <Container class="p-1.5 rounded-full bg-[#006cec]/10 dark:bg-[#5ca9ff]/14">
          <MagnifyingGlassIcon className="size-4 text-[#005cd4] dark:text-[#66b1ff]" />
        </Container>,
      )}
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
          <Github variant="mono" className={`size-3.5 ${INK_ICON}`} />,
          'GitHub',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('wiki'),
        logoPill(
          WIKI_PILL,
          <Wikipedia variant="mono" className={`size-3.5 ${INK_ICON}`} />,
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
        model.trigger_kind.eq('files'),
        logoPill(
          FILES_PILL,
          <FolderOpenIcon className="size-3.5 text-[#c46a00] dark:text-[#f5a756]" />,
          tx('Files', '文件'),
        ),
      )}
      {springPill(
        model.trigger_kind.eq('clipboard'),
        logoPill(
          CLIP_PILL,
          <ClipboardTextIcon className="size-3.5 text-[#1e8241] dark:text-[#67cc82]" />,
          'Clipboard',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('ai'),
        logoPill(
          AI_PILL,
          <SparkleIcon className="size-3.5 text-[#10A37F]" />,
          tx('AI Chat', 'AI 对话'),
        ),
      )}
      {springPill(
        model.trigger_kind.eq('emoji'),
        logoPill(
          EMOJI_PILL,
          <SmileyIcon className="size-3.5 text-[#D97706]" />,
          'Emoji',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('devtools'),
        logoPill(
          DEV_PILL,
          <TerminalWindowIcon className="size-3.5 text-[#0891B2]" />,
          'DevTools',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('case'),
        logoPill(
          CASE_PILL,
          <TextAaIcon className="size-3.5 text-[#0891B2]" />,
          'Case',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('color'),
        logoPill(
          COLOR_PILL,
          <PaletteIcon weight="duotone" className="size-3.5 text-[#DB2777]" />,
          'Color',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('rg'),
        logoPill(
          GREP_PILL,
          <FileMagnifyingGlassIcon className="size-3.5 text-[#EA580C]" />,
          'Grep',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('translate'),
        logoPill(
          TR_PILL,
          <TranslateIcon className="size-3.5 text-[#059669]" />,
          'Translate',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('bookmarks'),
        logoPill(
          GOOGLE_PILL,
          <BookmarkSimpleIcon className="size-3.5 text-[#005cd4] dark:text-[#66b1ff]" />,
          'Bookmarks',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('history'),
        logoPill(
          HISTORY_PILL,
          <ClockCounterClockwiseIcon className="size-3.5 text-[#0891B2] dark:text-[#64D2FF]" />,
          'History',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('bitwarden'),
        logoPill(
          VAULT_PILL,
          <KeyIcon className="size-3.5 text-[#175DDC] dark:text-[#60A5FA]" />,
          'Bitwarden',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('tailscale'),
        logoPill(
          NET_PILL,
          <GlobeIcon className="size-3.5 text-[#4F46E5] dark:text-[#818CF8]" />,
          'Tailscale',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('kill'),
        logoPill(
          KILL_PILL,
          <CpuIcon className="size-3.5 text-[#c81e2a] dark:text-[#ff7b7f]" />,
          'Processes',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('snippets'),
        logoPill(
          PLUG_PILL,
          <TextAaIcon className="size-3.5 text-[#6d5efc] dark:text-[#a78bfa]" />,
          'Snippets',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('code'),
        logoPill(
          DEV_PILL,
          <CodeIcon className="size-3.5 text-[#0891B2] dark:text-[#22D3EE]" />,
          'Projects',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('system'),
        logoPill(
          WIKI_PILL,
          <GearSixIcon className={`size-3.5 ${INK_ICON}`} />,
          'System',
        ),
      )}
      {springPill(
        model.trigger_kind.eq('quicklink'),
        logoPill(
          QUICKLINK_PILL,
          <LinkSimpleIcon className="size-3.5 text-[#005cd4] dark:text-[#66b1ff]" />,
          'Quicklink',
        ),
      )}
    </>
  );
}
