import {
  type BoolExpr,
  Button,
  batch,
  blur,
  Column,
  Container,
  type DrakiChild,
  type EventHandler,
  focus,
  focusNext,
  focusPrevious,
  Image,
  Modal,
  MouseArea,
  type NumExpr,
  Row,
  ScrollArea,
  Show,
  Spacer,
  Stack,
  type StrExpr,
  type StrInput,
  Switch,
  snapToEnd,
  Text,
  TextEditor,
  Tooltip,
  useShortcut,
  useShortcuts,
  useTheme,
  useUiState,
  useWindowTitle,
} from '@draki/core';
import { GpuiGlass, GpuiMarkdown } from '@draki/gpui-core';
import {
  GlassCapsule,
  GlassStatusBar,
  KitBadge,
  KitButton,
  KitDialog,
  KitDivider,
  KitInput,
} from '@draki/gpui-kit';
import { Motion, springs } from '@draki/motion';
import {
  AppStoreLogoIcon,
  AppWindowIcon,
  ArrowClockwiseIcon,
  ArrowRightIcon,
  ArrowSquareOutIcon,
  BookmarkSimpleIcon,
  BrowserIcon,
  CalculatorIcon,
  CaretRightIcon,
  CertificateIcon,
  CheckCircleIcon,
  ClipboardTextIcon,
  ClockCounterClockwiseIcon,
  CodeIcon,
  CommandIcon,
  CopyIcon,
  CpuIcon,
  CubeIcon,
  FileAudioIcon,
  FileCodeIcon,
  FileDocIcon,
  FileIcon,
  FileImageIcon,
  FileMagnifyingGlassIcon,
  FilePdfIcon,
  FilePptIcon,
  FileTextIcon,
  FileVideoIcon,
  FileXlsIcon,
  FileZipIcon,
  FolderIcon,
  FolderOpenIcon,
  GearSixIcon,
  GlobeIcon,
  HexagonIcon,
  ImageIcon,
  KeyboardIcon,
  KeyIcon,
  LightningIcon,
  LinkSimpleIcon,
  LockIcon,
  MagnifyingGlassIcon,
  MonitorIcon,
  MoonIcon,
  PackageIcon,
  PaletteIcon,
  PencilSimpleIcon,
  PlugIcon,
  PlugsConnectedIcon,
  PowerIcon,
  QrCodeIcon,
  ScanIcon,
  ShieldCheckIcon,
  SlidersHorizontalIcon,
  SmileyIcon,
  SparkleIcon,
  StackIcon,
  SunIcon,
  TerminalWindowIcon,
  TextAaIcon,
  TranslateIcon,
  TrashIcon,
  WarningCircleIcon,
  XIcon,
} from '@phosphor-icons/react/ssr';
import Duckduckgo from '@thesvg/react/duckduckgo';
import Github from '@thesvg/react/github';
import Wikipedia from '@thesvg/react/wikipedia';
import Youtube from '@thesvg/react/youtube';
import { SiGoogle } from 'react-icons/si';
import { actions, type DisplayItemExpr, model } from './.draki/page.gen';
import { geist, geistMono } from './fonts.ts';

const GLASS_SHELL =
  'w-full h-full rounded-[22px] bg-[#f7f8fa]/74 dark:bg-[#0d0f13]/78 border border-white/70 dark:border-white/14 shadow-2xl';

const ROW_CLS =
  'w-full px-2.5 py-2 rounded-xl border border-transparent bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/6 data-[active]:bg-[#006cec]/11 data-[active]:border-[#006cec]/22 data-[active]:hover:bg-[#006cec]/15 dark:data-[active]:bg-[#1e89fd]/18 dark:data-[active]:border-[#5ca9ff]/26';

const PREVIEW_ROW_CLS =
  'w-full px-2 py-1.5 rounded-lg border border-transparent bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8';

const ICON_TILE =
  'w-9 h-9 items-center content-center overflow-hidden rounded-xl bg-white/78 dark:bg-white/8 border border-[#151618]/7 dark:border-white/10 shadow-xs';

const ICON_BTN =
  'p-1.5 rounded-full bg-white/55 dark:bg-white/8 border border-[#151618]/8 dark:border-white/10 text-[#5a5c60] hover:bg-white/85 dark:text-[#b4b7be] dark:hover:bg-white/14';

const INK_ICON = 'text-[#1d2025] dark:text-[#e6e8ee]';
const MUTED_ICON = 'text-[#5a5c60] dark:text-[#a1a5ae]';

const PILL_TEXT = 'text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]';

const HINT = 'text-[11px] text-[#5a5c60] dark:text-[#97989b]';

const KBD_CHIP =
  'px-1.5 py-0.5 rounded-md bg-[#101213]/6 dark:bg-white/10 border border-[#151618]/10 dark:border-white/12';

const KBD_TEXT = 'text-[10px] font-medium text-[#3f4248] dark:text-[#c7cad1]';

const GOOGLE_PILL =
  'px-2.5 py-1 rounded-full bg-[#4285F4]/14 border border-[#4285F4]/30 shadow-xs';
const DUCK_PILL =
  'px-2.5 py-1 rounded-full bg-[#DE5833]/14 border border-[#DE5833]/32 shadow-xs';
const GITHUB_PILL =
  'px-2.5 py-1 rounded-full bg-black/8 border border-black/14 dark:bg-white/12 dark:border-white/18 shadow-xs';
const WIKI_PILL =
  'px-2.5 py-1 rounded-full bg-[#636363]/12 border border-[#636363]/22 dark:bg-white/10 dark:border-white/15 shadow-xs';
const YOUTUBE_PILL =
  'px-2.5 py-1 rounded-full bg-[#FF0033]/12 border border-[#FF0033]/28 shadow-xs';
const FILES_PILL =
  'px-2.5 py-1 rounded-full bg-[#ed8100]/14 border border-[#ed8100]/28 shadow-xs';
const CLIP_PILL =
  'px-2.5 py-1 rounded-full bg-[#27a453]/14 border border-[#27a453]/28 shadow-xs';
const AI_PILL =
  'px-2.5 py-1 rounded-full bg-[#10A37F]/16 border border-[#10A37F]/34 shadow-xs';
const EMOJI_PILL =
  'px-2.5 py-1 rounded-full bg-[#F59E0B]/16 border border-[#F59E0B]/32 shadow-xs';
const DEV_PILL =
  'px-2.5 py-1 rounded-full bg-[#06B6D4]/16 border border-[#06B6D4]/32 shadow-xs';
const TR_PILL =
  'px-2.5 py-1 rounded-full bg-[#10B981]/16 border border-[#10B981]/32 shadow-xs';
const VAULT_PILL =
  'px-2.5 py-1 rounded-full bg-[#175DDC]/16 border border-[#175DDC]/32 shadow-xs';
const NET_PILL =
  'px-2.5 py-1 rounded-full bg-[#4F46E5]/16 border border-[#4F46E5]/32 shadow-xs';
const KILL_PILL =
  'px-2.5 py-1 rounded-full bg-[#E12330]/14 border border-[#E12330]/28 shadow-xs';
const PLUG_PILL =
  'px-2.5 py-1 rounded-full bg-[#6d5efc]/15 border border-[#6d5efc]/30 shadow-xs';
const HISTORY_PILL =
  'px-2.5 py-1 rounded-full bg-[#64D2FF]/16 border border-[#64D2FF]/36 shadow-xs';
const CASE_PILL =
  'px-2.5 py-1 rounded-full bg-[#06B6D4]/16 border border-[#06B6D4]/32 shadow-xs';
const COLOR_PILL =
  'px-2.5 py-1 rounded-full bg-[#EC4899]/16 border border-[#EC4899]/32 shadow-xs';
const GREP_PILL =
  'px-2.5 py-1 rounded-full bg-[#F97316]/16 border border-[#F97316]/32 shadow-xs';
const QUICKLINK_PILL =
  'px-2.5 py-1 rounded-full bg-[#006CEC]/16 border border-[#006CEC]/32 shadow-xs';
const WINDOWS_PILL =
  'px-2.5 py-1 rounded-full bg-[#0A84FF]/16 border border-[#0A84FF]/32 shadow-xs';
const MENU_PILL =
  'px-2.5 py-1 rounded-full bg-[#8B5CF6]/16 border border-[#8B5CF6]/32 shadow-xs';
const WINDOW_PILL =
  'px-2.5 py-1 rounded-full bg-[#0A84FF]/14 border border-[#0A84FF]/30 shadow-xs';
const BUFFER_PILL =
  'px-2.5 py-1 rounded-full bg-[#ed8100]/14 border border-[#ed8100]/28 shadow-xs';
const HASH_PILL =
  'px-2.5 py-1 rounded-full bg-[#8B5CF6]/16 border border-[#8B5CF6]/32 shadow-xs';
const ARCHIVE_PILL =
  'px-2.5 py-1 rounded-full bg-[#F59E0B]/16 border border-[#F59E0B]/32 shadow-xs';
const TOP_PILL =
  'px-2.5 py-1 rounded-full bg-[#FF453A]/16 border border-[#FF453A]/32 shadow-xs';
const PORT_PILL =
  'px-2.5 py-1 rounded-full bg-[#EF4444]/16 border border-[#EF4444]/32 shadow-xs';
const TABS_PILL =
  'px-2.5 py-1 rounded-full bg-[#3B82F6]/16 border border-[#3B82F6]/32 shadow-xs';
const QR_PILL =
  'px-2.5 py-1 rounded-full bg-[#10B981]/16 border border-[#10B981]/32 shadow-xs';
const DOCKER_PILL =
  'px-2.5 py-1 rounded-full bg-[#0EA5E9]/16 border border-[#0EA5E9]/32 shadow-xs';
const K8S_PILL =
  'px-2.5 py-1 rounded-full bg-[#326CE5]/16 border border-[#326CE5]/32 shadow-xs';
const SSH_PILL =
  'px-2.5 py-1 rounded-full bg-[#14B8A6]/16 border border-[#14B8A6]/32 shadow-xs';
const CRATES_PILL =
  'px-2.5 py-1 rounded-full bg-[#DEA584]/18 border border-[#DEA584]/36 shadow-xs';
const NPM_PILL =
  'px-2.5 py-1 rounded-full bg-[#CB3837]/16 border border-[#CB3837]/32 shadow-xs';
const CLIPPER_PILL =
  'px-2.5 py-1 rounded-full bg-[#10B981]/16 border border-[#10B981]/32 shadow-xs';
const OTP_PILL =
  'px-2.5 py-1 rounded-full bg-[#10B981]/16 border border-[#10B981]/32 shadow-xs';
const JWT_PILL =
  'px-2.5 py-1 rounded-full bg-[#8B5CF6]/16 border border-[#8B5CF6]/32 shadow-xs';
const IMAGE_PILL =
  'px-2.5 py-1 rounded-full bg-[#EC4899]/16 border border-[#EC4899]/32 shadow-xs';
const PDF_PILL =
  'px-2.5 py-1 rounded-full bg-[#EF4444]/16 border border-[#EF4444]/32 shadow-xs';
const OCR_PILL =
  'px-2.5 py-1 rounded-full bg-[#06B6D4]/16 border border-[#06B6D4]/32 shadow-xs';

const NAV_ITEM =
  'w-full px-2.5 py-1.5 rounded-lg bg-transparent data-[active]:bg-[#d8e2ff] dark:data-[active]:bg-[#1e89fd]/22';

const SETTINGS_CARD =
  'w-full p-3.5 rounded-xl bg-white/82 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10';

const SETTINGS_SEG =
  'px-2.5 py-1 rounded-md bg-transparent data-[active]:bg-white data-[active]:shadow-sm dark:data-[active]:bg-[#22262e]';

const FIELD =
  'w-full text-[12px] bg-[#f1f4f7]/90 dark:bg-white/6 border border-[#151618]/10 dark:border-white/12 rounded-[10px]';

const CHOICE_BTN =
  'px-3 py-1.5 rounded-full bg-white/75 border border-[#151618]/10 dark:bg-white/8 dark:border-white/12 data-[active]:bg-[#006cec]/14 data-[active]:border-[#006cec]/35 dark:data-[active]:bg-[#1e89fd]/22 dark:data-[active]:border-[#5ca9ff]/40';

const TOGGLE_TRACK =
  'w-[38px] h-[22px] p-0.5 rounded-full border border-[#151618]/12 bg-[#101213]/8 shadow-xs dark:border-white/14 dark:bg-white/10 data-[active]:bg-[#27a453] data-[active]:border-[#1f8a44]/80 dark:data-[active]:bg-[#3dbe6a] dark:data-[active]:border-[#67cc82]/50';

const TOGGLE_KNOB =
  'w-4 h-4 rounded-full bg-white border border-black/10 shadow-sm dark:bg-[#f7f8fa] dark:border-white/80';

function toggleKnob(fromX: number, toX: number) {
  return (
    <Motion
      initial={{ x: fromX, opacity: 1 }}
      animate={{ x: toX, opacity: 1 }}
      transition={springs.snappy}
    >
      <Container class={TOGGLE_KNOB} />
    </Motion>
  );
}

function settingToggle(
  checked: BoolExpr,
  onToggle: EventHandler,
  enabledTestId: string,
  disabledTestId: string,
) {
  const face = (testId: string, fromX: number, toX: number) => (
    <Button
      data-testid={testId}
      data-active={checked}
      class={TOGGLE_TRACK}
      onClick={onToggle}
    >
      <Row class="w-full h-full items-center">{toggleKnob(fromX, toX)}</Row>
    </Button>
  );
  return checked.branch(
    face(enabledTestId, 0, 16),
    face(disabledTestId, 16, 0),
  );
}

function navLabel(active: BoolExpr, label: string) {
  return active.branch(
    <Text
      style={{ fontFamily: geist }}
      class="text-[13px] font-medium text-[#0059c5] dark:text-[#8ec4ff]"
    >
      {label}
    </Text>,
    <Text
      style={{ fontFamily: geist }}
      class="text-[13px] font-medium text-[#586065] dark:text-[#b4b7be]"
    >
      {label}
    </Text>,
  );
}

function settingsNav(
  testId: string,
  active: BoolExpr,
  onClick: EventHandler,
  icon: DrakiChild,
  label: string,
  count?: NumExpr,
) {
  return (
    <Button
      data-testid={testId}
      data-active={active}
      class={NAV_ITEM}
      onClick={onClick}
    >
      <Row class="w-full items-center gap-2">
        {icon}
        {navLabel(active, label)}
        <Spacer />
        {count ? (
          <Container class="px-1.5 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/10">
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#586065] dark:text-[#c7cad1]"
            >
              {count}
            </Text>
          </Container>
        ) : null}
      </Row>
    </Button>
  );
}

function toneIcon(
  active: BoolExpr,
  idle: string,
  on: string,
  icon: (className: string) => DrakiChild,
) {
  return active.branch(icon(on), icon(idle));
}

function logoPill(tone: string, icon: unknown, label: StrInput) {
  return (
    <Container data-testid="spark-trigger-pill" class={tone}>
      <Row class="gap-1.5 items-center">
        {icon}
        <Text style={{ fontFamily: geist }} class={PILL_TEXT}>
          {label}
        </Text>
      </Row>
    </Container>
  );
}

function springPill(when: BoolExpr, child: unknown) {
  return (
    <Motion
      when={when}
      unmountOnExit
      initial={{ opacity: 0, scale: 0.88, x: -8 }}
      animate={{ opacity: 1, scale: 1, x: 0 }}
      exit={{ opacity: 0, scale: 0.92 }}
      transition={springs.snappy}
    >
      {child}
    </Motion>
  );
}

const FILE_FOLDER = 'text-[#2563eb] dark:text-[#60a5fa]';
const FILE_PDF = 'text-[#ef4444] dark:text-[#f87171]';
const FILE_IMAGE = 'text-[#0ea5e9] dark:text-[#38bdf8]';
const FILE_VIDEO = 'text-[#0284c7] dark:text-[#38bdf8]';
const FILE_AUDIO = 'text-[#f59e0b] dark:text-[#fbbf24]';
const FILE_ARCHIVE = 'text-[#d97706] dark:text-[#fbbf24]';
const FILE_DOC = 'text-[#3b82f6] dark:text-[#60a5fa]';
const FILE_SHEET = 'text-[#10b981] dark:text-[#34d399]';
const FILE_SLIDE = 'text-[#f97316] dark:text-[#fb923c]';
const FILE_CODE = 'text-[#14b8a6] dark:text-[#2dd4bf]';

// GPUI 0.3 Svg::paint rasterizes an alpha mask and tints it with style.text.color.
// Every icon needs an explicit text color. Duotone uses opacity 0.2 in that mask.
// Brand marks use @thesvg mono silhouettes; full-color variants collapse to one blob.
function fileTypeIcon(category: StrExpr, sizeClass: string) {
  const icon = (node: DrakiChild) => node;
  return category
    .eq('folder')
    .branch(
      icon(
        <FolderIcon
          weight="duotone"
          className={`${FILE_FOLDER} ${sizeClass}`}
        />,
      ),
      category
        .eq('pdf')
        .branch(
          icon(
            <FilePdfIcon
              weight="duotone"
              className={`${FILE_PDF} ${sizeClass}`}
            />,
          ),
          category
            .eq('image')
            .branch(
              icon(
                <FileImageIcon
                  weight="duotone"
                  className={`${FILE_IMAGE} ${sizeClass}`}
                />,
              ),
              category
                .eq('video')
                .branch(
                  icon(
                    <FileVideoIcon
                      weight="duotone"
                      className={`${FILE_VIDEO} ${sizeClass}`}
                    />,
                  ),
                  category
                    .eq('audio')
                    .branch(
                      icon(
                        <FileAudioIcon
                          weight="duotone"
                          className={`${FILE_AUDIO} ${sizeClass}`}
                        />,
                      ),
                      category
                        .eq('archive')
                        .branch(
                          icon(
                            <FileZipIcon
                              weight="duotone"
                              className={`${FILE_ARCHIVE} ${sizeClass}`}
                            />,
                          ),
                          category
                            .eq('document')
                            .branch(
                              icon(
                                <FileDocIcon
                                  weight="duotone"
                                  className={`${FILE_DOC} ${sizeClass}`}
                                />,
                              ),
                              category
                                .eq('spreadsheet')
                                .branch(
                                  icon(
                                    <FileXlsIcon
                                      weight="duotone"
                                      className={`${FILE_SHEET} ${sizeClass}`}
                                    />,
                                  ),
                                  category
                                    .eq('presentation')
                                    .branch(
                                      icon(
                                        <FilePptIcon
                                          weight="duotone"
                                          className={`${FILE_SLIDE} ${sizeClass}`}
                                        />,
                                      ),
                                      category
                                        .eq('code')
                                        .branch(
                                          icon(
                                            <FileCodeIcon
                                              weight="duotone"
                                              className={`${FILE_CODE} ${sizeClass}`}
                                            />,
                                          ),
                                          category
                                            .eq('text')
                                            .branch(
                                              icon(
                                                <FileTextIcon
                                                  weight="duotone"
                                                  className={`${MUTED_ICON} ${sizeClass}`}
                                                />,
                                              ),
                                              icon(
                                                <FileIcon
                                                  weight="duotone"
                                                  className={`${MUTED_ICON} ${sizeClass}`}
                                                />,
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
    );
}

function resultIcon(key: StrExpr) {
  return key.eq('google').branch(
    <SiGoogle className="size-[22px] text-[#4285F4]" />,
    key.eq('duckduckgo').branch(
      <Duckduckgo variant="mono" className="size-[22px] text-[#DE5833]" />,
      key.eq('github').branch(
        <Github variant="mono" className={`size-[22px] ${INK_ICON}`} />,
        key.eq('wiki').branch(
          <Wikipedia variant="mono" className={`size-[22px] ${INK_ICON}`} />,
          key.eq('youtube').branch(
            <Youtube variant="mono" className="size-[22px] text-[#FF0033]" />,
            key.eq('folder').branch(
              <FolderOpenIcon
                weight="fill"
                className="size-[22px] text-[#c46a00] dark:text-[#f5a756]"
              />,
              key.eq('file').branch(
                <FileTextIcon
                  weight="fill"
                  className="size-[22px] text-[#005cd4] dark:text-[#66b1ff]"
                />,
                key.eq('calc').branch(
                  <CalculatorIcon
                    weight="fill"
                    className="size-[22px] text-[#005cd4] dark:text-[#66b1ff]"
                  />,
                  key.eq('clipboard').branch(
                    <ClipboardTextIcon
                      weight="fill"
                      className="size-[22px] text-[#1e8241] dark:text-[#67cc82]"
                    />,
                    key
                      .eq('sparkle')
                      .or(key.eq('sparkles'))
                      .branch(
                        <SparkleIcon
                          weight="fill"
                          className="size-[22px] text-[#10A37F]"
                        />,
                        key.eq('globe').branch(
                          <GlobeIcon
                            weight="fill"
                            className="size-[22px] text-[#4F46E5] dark:text-[#818CF8]"
                          />,
                          key.eq('bookmark').branch(
                            <BookmarkSimpleIcon
                              weight="fill"
                              className="size-[22px] text-[#005cd4] dark:text-[#66b1ff]"
                            />,
                            key
                              .eq('shield')
                              .or(key.eq('key'))
                              .branch(
                                <ShieldCheckIcon
                                  weight="fill"
                                  className="size-[22px] text-[#175DDC] dark:text-[#60A5FA]"
                                />,
                                key.eq('snippet').branch(
                                  <TextAaIcon
                                    weight="fill"
                                    className="size-[22px] text-[#6d5efc] dark:text-[#a78bfa]"
                                  />,
                                  key.eq('code').branch(
                                    <CodeIcon
                                      weight="fill"
                                      className="size-[22px] text-[#0891B2] dark:text-[#22D3EE]"
                                    />,
                                    key
                                      .eq('cpu')
                                      .or(key.eq('process'))
                                      .branch(
                                        <CpuIcon
                                          weight="fill"
                                          className="size-[22px] text-[#c81e2a] dark:text-[#ff7b7f]"
                                        />,
                                        key.eq('lock').branch(
                                          <LockIcon
                                            weight="fill"
                                            className={`size-[22px] ${MUTED_ICON}`}
                                          />,
                                          key
                                            .eq('sleep')
                                            .or(key.eq('theme'))
                                            .branch(
                                              <MoonIcon
                                                weight="fill"
                                                className="size-[22px] text-[#6d5efc] dark:text-[#a78bfa]"
                                              />,
                                              key.eq('display').branch(
                                                <MonitorIcon
                                                  weight="fill"
                                                  className={`size-[22px] ${MUTED_ICON}`}
                                                />,
                                                key.eq('trash').branch(
                                                  <TrashIcon
                                                    weight="fill"
                                                    className="size-[22px] text-[#c81e2a] dark:text-[#ff7b7f]"
                                                  />,
                                                  key
                                                    .eq('restart')
                                                    .or(key.eq('refresh'))
                                                    .branch(
                                                      <ArrowClockwiseIcon
                                                        weight="fill"
                                                        className="size-[22px] text-[#005cd4] dark:text-[#66b1ff]"
                                                      />,
                                                      key.eq('power').branch(
                                                        <PowerIcon
                                                          weight="fill"
                                                          className="size-[22px] text-[#c81e2a] dark:text-[#ff7b7f]"
                                                        />,
                                                        key
                                                          .eq('search')
                                                          .or(key.eq('web'))
                                                          .branch(
                                                            <MagnifyingGlassIcon
                                                              weight="fill"
                                                              className="size-[22px] text-[#005cd4] dark:text-[#66b1ff]"
                                                            />,
                                                            key
                                                              .eq('system')
                                                              .branch(
                                                                <CommandIcon
                                                                  weight="fill"
                                                                  className={`size-[22px] ${MUTED_ICON}`}
                                                                />,
                                                                key
                                                                  .eq('plugin')
                                                                  .branch(
                                                                    <PlugIcon
                                                                      weight="fill"
                                                                      className="size-[22px] text-[#6d5efc] dark:text-[#a78bfa]"
                                                                    />,
                                                                    key
                                                                      .eq('app')
                                                                      .branch(
                                                                        <AppStoreLogoIcon
                                                                          weight="fill"
                                                                          className="size-[22px] text-[#0A84FF] dark:text-[#64D2FF]"
                                                                        />,
                                                                        key
                                                                          .eq(
                                                                            'setting',
                                                                          )
                                                                          .or(
                                                                            key.eq(
                                                                              'settings',
                                                                            ),
                                                                          )
                                                                          .branch(
                                                                            <GearSixIcon
                                                                              weight="fill"
                                                                              className={`size-[22px] ${MUTED_ICON}`}
                                                                            />,
                                                                            <AppWindowIcon
                                                                              weight="fill"
                                                                              className={`size-[22px] ${MUTED_ICON}`}
                                                                            />,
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
      ),
    ),
  );
}

const RESULT_SLOT = 'w-9 h-9 items-center content-center';

function resultGlyph(
  iconKey: StrExpr,
  iconPath: StrExpr,
  iconCategory: StrExpr,
  swatch: StrExpr,
) {
  const glyph = iconKey.eq('palette').branch(
    <PaletteIcon weight="duotone" className="size-[22px] text-[#EC4899]" />,
    iconKey.eq('qrcode').branch(
      <QrCodeIcon weight="duotone" className="size-[22px] text-[#10B981]" />,
      iconKey.eq('image').branch(
        <ImageIcon weight="duotone" className="size-[22px] text-[#EC4899]" />,
        iconKey.eq('archive').branch(
          <FileZipIcon
            weight="duotone"
            className="size-[22px] text-[#F59E0B]"
          />,
          iconKey
            .eq('container')
            .or(iconKey.eq('docker'))
            .branch(
              <CubeIcon
                weight="duotone"
                className="size-[22px] text-[#0EA5E9]"
              />,
              iconKey
                .eq('kubernetes')
                .branch(
                  <HexagonIcon
                    weight="duotone"
                    className="size-[22px] text-[#326CE5]"
                  />,
                  iconKey
                    .eq('network')
                    .branch(
                      <PlugsConnectedIcon
                        weight="duotone"
                        className="size-[22px] text-[#EF4444]"
                      />,
                      iconKey
                        .eq('package')
                        .branch(
                          <PackageIcon
                            weight="duotone"
                            className="size-[22px] text-[#DEA584]"
                          />,
                          iconKey
                            .eq('file')
                            .or(iconKey.eq('folder'))
                            .branch(
                              fileTypeIcon(iconCategory, 'size-[22px]'),
                              resultIcon(iconKey),
                            ),
                        ),
                    ),
                ),
            ),
        ),
      ),
    ),
  );
  const iconTile = iconPath
    .isEmpty()
    .not()
    .branch(
      <Container class={RESULT_SLOT}>
        <Image filePath={iconPath} contentFit="cover" className="w-9 h-9" />
      </Container>,
      <Container class={RESULT_SLOT}>
        <Container class={ICON_TILE}>{glyph}</Container>
      </Container>,
    );
  return swatch
    .isEmpty()
    .not()
    .branch(
      <Container class={RESULT_SLOT}>
        <Container
          data-testid="spark-color-swatch"
          class="w-9 h-9 rounded-xl border border-black/10 dark:border-white/20 shadow-xs"
          style={{ backgroundColor: swatch }}
        />
      </Container>,
      iconTile,
    );
}

function resultIconWithLeap(
  iconKey: StrExpr,
  iconPath: StrExpr,
  iconCategory: StrExpr,
  swatch: StrExpr,
  idx: NumExpr,
) {
  const offset = idx.sub(model.visible_first_index);
  const showBadge = model.vim_mode
    .and(model.vim_normal)
    .and(offset.gte(0))
    .and(offset.lt(9));
  return (
    <Stack class="w-9 h-9">
      {resultGlyph(iconKey, iconPath, iconCategory, swatch)}
      {showBadge.branch(
        <Container
          data-testid="spark-leap-index"
          class="w-4 h-4 rounded-md bg-[#4f46e5] border border-[#f59e0b] items-center content-center"
        >
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10px] font-bold text-white"
          >
            {offset.add(1).format()}
          </Text>
        </Container>,
      )}
    </Stack>
  );
}

function leapKeyLabel(letter: StrExpr) {
  return (
    <Text
      style={{ fontFamily: geistMono }}
      class="text-[10px] font-bold text-white"
    >
      {letter}
    </Text>
  );
}

function leapLetterBadge(letter: StrExpr) {
  return letter
    .eq('A')
    .branch(
      <Container class="w-4 h-4 rounded-md items-center content-center border bg-[#10b981] border-[#047857]">
        {leapKeyLabel(letter)}
      </Container>,
      letter
        .eq('S')
        .branch(
          <Container class="w-4 h-4 rounded-md items-center content-center border bg-[#0ea5e9] border-[#0369a1]">
            {leapKeyLabel(letter)}
          </Container>,
          letter
            .eq('D')
            .branch(
              <Container class="w-4 h-4 rounded-md items-center content-center border bg-[#8b5cf6] border-[#6d28d9]">
                {leapKeyLabel(letter)}
              </Container>,
              letter
                .eq('F')
                .branch(
                  <Container class="w-4 h-4 rounded-md items-center content-center border bg-[#f59e0b] border-[#b45309]">
                    {leapKeyLabel(letter)}
                  </Container>,
                  <Container class="w-4 h-4 rounded-md items-center content-center border bg-[#f43f5e] border-[#be123c]">
                    {leapKeyLabel(letter)}
                  </Container>,
                ),
            ),
        ),
    );
}

function secondaryGlyph(iconKey: StrExpr, iconPath: StrExpr) {
  return iconPath
    .isEmpty()
    .not()
    .branch(
      <Image filePath={iconPath} contentFit="contain" className="w-4 h-4" />,
      iconKey
        .eq('finder')
        .or(iconKey.eq('folder'))
        .branch(
          <FolderOpenIcon className="size-4 text-[#c46a00] dark:text-[#f5a756]" />,
          iconKey
            .eq('vscode')
            .or(iconKey.eq('code'))
            .branch(
              <CodeIcon className="size-4 text-[#0891B2] dark:text-[#22D3EE]" />,
              iconKey
                .eq('terminal')
                .branch(
                  <TerminalWindowIcon className="size-4 text-[#0891B2]" />,
                  iconKey
                    .eq('copy')
                    .branch(
                      <CopyIcon className="size-4 text-[#5a5c60] dark:text-[#c7cad1]" />,
                      iconKey
                        .eq('copy-absolute')
                        .branch(
                          <ClipboardTextIcon className="size-4 text-[#1e8241] dark:text-[#67cc82]" />,
                          iconKey
                            .eq('filename')
                            .branch(
                              <TextAaIcon className="size-4 text-[#6d5efc] dark:text-[#a78bfa]" />,
                              <CopyIcon className="size-4 text-[#5a5c60] dark:text-[#c7cad1]" />,
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
}

function secondaryChip(
  action: {
    icon_key: StrExpr;
    icon_path: StrExpr;
    tooltip: StrExpr;
    letter: StrExpr;
  },
  testId: string,
  hint: string,
  onClick: EventHandler,
) {
  return (
    <Tooltip content={action.tooltip}>
      <Button
        data-testid={testId}
        class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
        onClick={onClick}
      >
        <Row class="gap-1 items-center">
          {model.vim_mode
            .and(model.vim_normal)
            .branch(leapLetterBadge(action.letter))}
          <Container class={KBD_CHIP}>
            <Text style={{ fontFamily: geistMono }} class={KBD_TEXT}>
              {hint}
            </Text>
          </Container>
          {secondaryGlyph(action.icon_key, action.icon_path)}
        </Row>
      </Button>
    </Tooltip>
  );
}

function footerHint(label: string, hint: string) {
  return (
    <Row class="gap-1 items-center">
      <Container class={KBD_CHIP}>
        <Text style={{ fontFamily: geistMono }} class={KBD_TEXT}>
          {hint}
        </Text>
      </Container>
      <Text style={{ fontFamily: geist }} class={HINT}>
        {label}
      </Text>
    </Row>
  );
}

function inlineControl(item: DisplayItemExpr) {
  return item.control_kind.eq('toggle').branch(
    <Container
      data-testid="spark-inline-toggle"
      class="items-center content-center"
    >
      <Switch
        checked={item.control_checked}
        onToggle={actions.activateControl(item.id, '')}
      />
    </Container>,
    <Row class="gap-1 items-center">
      {item.control_options.each(
        choice => (
          <Button
            data-testid="spark-inline-choice"
            data-active={choice.value.eq(item.control_value)}
            class="px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10 data-[active]:bg-[#006cec]/16 data-[active]:border-[#006cec]/40"
            onClick={actions.activateControl(item.id, choice.value)}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
            >
              {choice.label}
            </Text>
          </Button>
        ),
        { key: choice => choice.value },
      )}
    </Row>,
  );
}

function resultRow(
  item: DisplayItemExpr,
  idx: NumExpr,
  rowClass: string,
  titleClass: string,
) {
  const body = (
    <Row class={rowClass}>
      {resultIconWithLeap(
        item.icon_key,
        item.icon_path,
        item.icon_category,
        item.swatch,
        idx,
      )}
      <Column class="gap-0 overflow-hidden">
        <Text
          style={{ fontFamily: geist }}
          data-active={model.selected_index.eq(idx)}
          class={titleClass}
        >
          {item.title}
        </Text>
        <Text style={{ fontFamily: geist }} class={HINT}>
          {item.subtitle}
        </Text>
      </Column>
      <Spacer />
      {resultTrailing(item.badge, model.selected_index.eq(idx))}
    </Row>
  );
  return item.control_kind.isEmpty().branch(
    <KitButton
      variant="ghost"
      data-active={model.selected_index.eq(idx)}
      className={ROW_CLS}
      onClick={batch(actions.selectIndex(idx), actions.activateSelected)}
    >
      {body}
    </KitButton>,
    <Row class="w-full gap-1 items-center">
      <KitButton
        variant="ghost"
        data-active={model.selected_index.eq(idx)}
        className={ROW_CLS}
        onClick={actions.selectIndex(idx)}
      >
        {body}
      </KitButton>
      {inlineControl(item)}
    </Row>,
  );
}

function resultTrailing(badge: StrExpr, selected: BoolExpr) {
  return badge
    .isEmpty()
    .not()
    .branch(
      <KitBadge variant="glass" className="px-2 py-0.5 text-[10px]">
        {badge}
      </KitBadge>,
      selected.branch(
        <ArrowRightIcon className="size-3.5 text-[#005cd4] dark:text-[#8ec4ff]" />,
        <Container class="w-0 h-0" />,
      ),
    );
}

function backgroundScroll(
  enabled: BoolExpr,
  testId: string,
  className: string,
  render: () => DrakiChild,
) {
  return enabled.branch(
    <ScrollArea id={testId} data-testid={testId} class={className}>
      {render()}
    </ScrollArea>,
    <Container data-testid={testId} class="w-full h-full overflow-hidden">
      {render()}
    </Container>,
  );
}

const RESULT_LIST_CLASS = 'w-full h-full px-2.5 py-2 gap-1';

function resultsScroll(enabled: BoolExpr, render: () => DrakiChild) {
  return enabled.branch(
    <ScrollArea
      id="spark-results"
      data-testid="spark-results"
      class={RESULT_LIST_CLASS}
    >
      {render()}
    </ScrollArea>,
    <Container
      data-testid="spark-results"
      class="w-full h-full overflow-hidden"
    >
      <Column class={RESULT_LIST_CLASS}>{render()}</Column>
    </Container>,
  );
}

export default function SparkPage() {
  useWindowTitle('Spark');
  const theme = useTheme();
  const [tokenDraft, setTokenDraft] = useUiState('', 'githubToken');
  const [settingsTab, setSettingsTab] = useUiState('general', 'settingsTab');
  const [pluginFilter, setPluginFilter] = useUiState('all', 'pluginFilter');

  const mainLauncherActive = model.show_settings
    .or(model.show_onboarding)
    .or(model.show_snippet_fill)
    .not();

  useShortcut('Backspace', actions.exitTrigger, {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive
      .and(model.query_input.isEmpty())
      .and(model.trigger_kind.eq('none').not()),
  });
  useShortcut('ArrowDown', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('ArrowUp', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('ArrowRight', actions.previewSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_preview_right),
  });
  useShortcut('ArrowRight', actions.drillIntoSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_drill_right),
  });
  useShortcut('CmdOrCtrl+ArrowRight', actions.previewSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_preview_right),
  });
  useShortcut('CmdOrCtrl+ArrowRight', actions.drillIntoSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_drill_right),
  });
  useShortcut('ArrowLeft', actions.stepBack, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_step_left),
  });
  useShortcut('Enter', actions.submitSnippetFill, {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Enter', actions.activateSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('CmdOrCtrl+Enter', actions.activateSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('Tab', focusNext(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Shift+Tab', focusPrevious(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Tab', actions.autocompleteSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+1', actions.activateSecondary(0), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+2', actions.activateSecondary(1), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+3', actions.activateSecondary(2), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+4', actions.activateSecondary(3), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+5', actions.activateSecondary(4), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcuts(
    {
      'Shift+Enter': actions.revealSelectedInFinder,
      'CmdOrCtrl+ArrowLeft': actions.stepBack,
      'CmdOrCtrl+P': actions.previewSelected,
      'CmdOrCtrl+R': actions.revealSelectedInFinder,
      'CmdOrCtrl+Shift+C': actions.copySelectedPath,
      'Alt+Cmd+V': actions.openClipboard,
      'Ctrl+Shift+V': actions.openClipboard,
      'CmdOrCtrl+,': actions.toggleSettings,
    },
    { allowInInput: true },
  );
  useShortcut('CmdOrCtrl+Shift+B', actions.toggleBufferSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+B', actions.toggleBufferSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });

  const insertVimActive = model.vim_mode
    .and(model.vim_normal.not())
    .and(mainLauncherActive);
  const normalModeActive = model.vim_mode
    .and(model.vim_normal)
    .and(mainLauncherActive)
    .and(model.show_cheatsheet.not());
  const cheatToggle = mainLauncherActive
    .and(model.vim_mode)
    .and(model.vim_normal.or(model.show_cheatsheet));
  const enterNormalGuard = model.vim_mode
    .and(model.vim_normal.not())
    .and(mainLauncherActive);
  const otherEscapeGuard = enterNormalGuard.not();

  useShortcut('Escape', batch(actions.handleEscape, blur()), {
    allowInInput: true,
    when: enterNormalGuard,
  });
  useShortcut('Ctrl+[', batch(actions.handleEscape, blur()), {
    allowInInput: true,
    when: enterNormalGuard,
  });
  useShortcut('Escape', batch(actions.handleEscape, focus('spark-query')), {
    allowInInput: true,
    when: otherEscapeGuard,
  });
  useShortcut('Ctrl+[', batch(actions.handleEscape, focus('spark-query')), {
    allowInInput: true,
    when: otherEscapeGuard,
  });
  useShortcut('Ctrl+N', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+J', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+K', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+P', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+U', actions.setQuery(''), {
    allowInInput: true,
    when: insertVimActive,
  });
  useShortcut('Cmd+Backspace', actions.setQuery(''), {
    allowInInput: true,
    when: insertVimActive,
  });

  useShortcut(
    'I',
    batch(actions.enterInsert, focus('spark-query'), snapToEnd('spark-query')),
    {
      allowInInput: true,
      when: normalModeActive,
    },
  );
  useShortcut(
    '/',
    batch(actions.enterInsert, focus('spark-query'), snapToEnd('spark-query')),
    {
      allowInInput: true,
      when: normalModeActive,
    },
  );
  useShortcut('1', actions.jumpVisibleDigit(1), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('2', actions.jumpVisibleDigit(2), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('3', actions.jumpVisibleDigit(3), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('4', actions.jumpVisibleDigit(4), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('5', actions.jumpVisibleDigit(5), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('6', actions.jumpVisibleDigit(6), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('7', actions.jumpVisibleDigit(7), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('8', actions.jumpVisibleDigit(8), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('9', actions.jumpVisibleDigit(9), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('A', actions.activateLeapAction(0), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('S', actions.activateLeapAction(1), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('D', actions.activateLeapAction(2), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('F', actions.activateLeapAction(3), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('G', actions.activateLeapAction(4), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('J', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('K', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('H', actions.collapsePreviewOrParent, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('L', actions.expandPreviewOrDrill, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('0', actions.jumpFirst, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Shift+G', actions.jumpLast, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+F', actions.pageDown, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+B', actions.pageUp, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+D', actions.halfPageDown, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+U', actions.halfPageUp, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+O', actions.jumpBack, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+I', actions.jumpForward, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Space', actions.vimSpace, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Y', actions.yankSelected, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Shift+J', actions.scrollPreviewDown, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('Shift+K', actions.scrollPreviewUp, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('Alt+ArrowDown', actions.scrollPreviewDown, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('Alt+ArrowUp', actions.scrollPreviewUp, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('Cmd+Y', actions.quickLookSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('Shift+/', actions.toggleCheatsheet, {
    allowInInput: true,
    when: cheatToggle,
  });

  const pluginLabel = model.trigger_label
    .isEmpty()
    .select('Plugin', model.trigger_label);
  const backgroundScrollEnabled = model.show_settings
    .or(model.show_onboarding)
    .not();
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
              <Container class="w-full px-4 py-3.5 bg-white/32 dark:bg-white/3">
                <Row class="w-full gap-2.5 items-center">
                  <Row class="gap-0 items-center">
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
                        'Google',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('duckduckgo'),
                      logoPill(
                        DUCK_PILL,
                        <Duckduckgo
                          variant="mono"
                          className="size-3.5 text-[#DE5833]"
                        />,
                        'DuckDuckGo',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('github'),
                      logoPill(
                        GITHUB_PILL,
                        <Github
                          variant="mono"
                          className={`size-3.5 ${INK_ICON}`}
                        />,
                        'GitHub',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('wiki'),
                      logoPill(
                        WIKI_PILL,
                        <Wikipedia
                          variant="mono"
                          className={`size-3.5 ${INK_ICON}`}
                        />,
                        'Wiki',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('youtube'),
                      logoPill(
                        YOUTUBE_PILL,
                        <Youtube
                          variant="mono"
                          className="size-3.5 text-[#FF0033]"
                        />,
                        'YouTube',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('files'),
                      logoPill(
                        FILES_PILL,
                        <FolderOpenIcon className="size-3.5 text-[#c46a00] dark:text-[#f5a756]" />,
                        'Files',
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
                        'AI Chat',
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
                        <PaletteIcon
                          weight="duotone"
                          className="size-3.5 text-[#DB2777]"
                        />,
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
                    {springPill(
                      model.trigger_kind.eq('windows'),
                      logoPill(
                        WINDOWS_PILL,
                        <AppWindowIcon className="size-3.5 text-[#0A84FF] dark:text-[#64D2FF]" />,
                        'Windows',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('menu'),
                      logoPill(
                        MENU_PILL,
                        <CommandIcon className="size-3.5 text-[#8B5CF6] dark:text-[#C4B5FD]" />,
                        'Menu Bar',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('window'),
                      logoPill(
                        WINDOW_PILL,
                        <MonitorIcon className="size-3.5 text-[#0A84FF] dark:text-[#64D2FF]" />,
                        'Window',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('buffer'),
                      logoPill(
                        BUFFER_PILL,
                        <StackIcon className="size-3.5 text-[#c46a00] dark:text-[#f5a756]" />,
                        'Buffer',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('hash'),
                      logoPill(
                        HASH_PILL,
                        <ShieldCheckIcon className="size-3.5 text-[#8B5CF6]" />,
                        'Hash',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('archive'),
                      logoPill(
                        ARCHIVE_PILL,
                        <FileZipIcon className="size-3.5 text-[#F59E0B]" />,
                        'Archive',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('top'),
                      logoPill(
                        TOP_PILL,
                        <CpuIcon className="size-3.5 text-[#FF453A]" />,
                        'Processes',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('port'),
                      logoPill(
                        PORT_PILL,
                        <PlugsConnectedIcon className="size-3.5 text-[#EF4444]" />,
                        'Ports',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('tabs'),
                      logoPill(
                        TABS_PILL,
                        <BrowserIcon className="size-3.5 text-[#3B82F6]" />,
                        'Tabs',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('qr'),
                      logoPill(
                        QR_PILL,
                        <QrCodeIcon className="size-3.5 text-[#10B981]" />,
                        'QR Code',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('docker'),
                      logoPill(
                        DOCKER_PILL,
                        <CubeIcon className="size-3.5 text-[#0EA5E9]" />,
                        'Docker',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('k8s'),
                      logoPill(
                        K8S_PILL,
                        <HexagonIcon className="size-3.5 text-[#326CE5]" />,
                        'Kubernetes',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('ssh'),
                      logoPill(
                        SSH_PILL,
                        <TerminalWindowIcon className="size-3.5 text-[#14B8A6]" />,
                        'SSH',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('crates'),
                      logoPill(
                        CRATES_PILL,
                        <PackageIcon className="size-3.5 text-[#C2410C] dark:text-[#DEA584]" />,
                        'Crates',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('npm'),
                      logoPill(
                        NPM_PILL,
                        <PackageIcon className="size-3.5 text-[#CB3837]" />,
                        'npm',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('clip'),
                      logoPill(
                        CLIPPER_PILL,
                        <GlobeIcon className="size-3.5 text-[#10B981]" />,
                        'Clipper',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('otp'),
                      logoPill(
                        OTP_PILL,
                        <KeyIcon className="size-3.5 text-[#10B981]" />,
                        '2FA / Secrets',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('jwt'),
                      logoPill(
                        JWT_PILL,
                        <CertificateIcon className="size-3.5 text-[#8B5CF6]" />,
                        'JWT / Cert',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('image'),
                      logoPill(
                        IMAGE_PILL,
                        <ImageIcon className="size-3.5 text-[#EC4899]" />,
                        'Image & Scan',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('pdf'),
                      logoPill(
                        PDF_PILL,
                        <FilePdfIcon className="size-3.5 text-[#EF4444]" />,
                        'PDF',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('ocr'),
                      logoPill(
                        OCR_PILL,
                        <ScanIcon className="size-3.5 text-[#06B6D4]" />,
                        'OCR & QR',
                      ),
                    )}
                    {springPill(
                      model.trigger_kind.eq('plugin'),
                      logoPill(
                        PLUG_PILL,
                        <PlugIcon className="size-3.5 text-[#6d5efc] dark:text-[#a78bfa]" />,
                        pluginLabel,
                      ),
                    )}
                    {springPill(
                      knownTrigger.not(),
                      logoPill(
                        PLUG_PILL,
                        <SparkleIcon className="size-3.5 text-[#005cd4] dark:text-[#66b1ff]" />,
                        pluginLabel,
                      ),
                    )}
                  </Row>

                  <MouseArea
                    onClick={batch(actions.enterInsert, focus('spark-query'))}
                  >
                    <KitInput
                      id="spark-query"
                      data-testid="spark-query"
                      style={{ fontFamily: geist }}
                      disabled={model.vim_normal}
                      placeholder={model.trigger_placeholder
                        .isEmpty()
                        .select(
                          'Search apps, files, math, or gg · ddg · gpt · gh · cb · /',
                          model.trigger_placeholder,
                        )}
                      value={model.query_input}
                      onChange={actions.setQueryInput}
                      appearance={false}
                      bordered={false}
                      className="w-full px-0 py-0 text-[18px] font-normal bg-transparent border-0 rounded-none dark:bg-transparent"
                    />
                  </MouseArea>

                  {model.buffer_count.gt(0).branch(
                    <Tooltip content="Show file buffer">
                      <Button
                        data-testid="spark-buffer-pill"
                        class="px-2 py-0.5 rounded-full bg-[#ed8100]/14 border border-[#ed8100]/28"
                        onClick={batch(
                          actions.setQuery('buf '),
                          focus('spark-query'),
                        )}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[11px] font-medium text-[#c46a00] dark:text-[#f5a756]"
                        >
                          {model.buffer_count} buffered
                        </Text>
                      </Button>
                    </Tooltip>,
                  )}

                  {model.vim_mode.and(model.vim_normal).branch(
                    <Container
                      data-testid="spark-vim-mode"
                      class="px-2 py-0.5 rounded-full bg-[#7c3aed]/18 border border-[#f59e0b]/70"
                    >
                      <Text
                        style={{ fontFamily: geistMono }}
                        class="text-[10px] font-bold text-[#b45309] dark:text-[#fbbf24]"
                      >
                        NORMAL
                      </Text>
                    </Container>,
                    model.vim_mode.branch(
                      <Container
                        data-testid="spark-vim-mode"
                        class="px-2 py-0.5 rounded-full"
                      >
                        <Text
                          style={{ fontFamily: geistMono }}
                          class="text-[10px] font-medium text-[#8b8e95] dark:text-[#6f737b]"
                        >
                          INSERT
                        </Text>
                      </Container>,
                    ),
                  )}

                  {model.searching.branch(
                    <GlassCapsule className="px-2.5 py-0.5">
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[11px] font-medium text-[#005cd4] dark:text-[#8ec4ff]"
                      >
                        Searching…
                      </Text>
                    </GlassCapsule>,
                  )}

                  {model.query
                    .isEmpty()
                    .not()
                    .branch(
                      <Motion
                        whileHover={{ scale: 1.07 }}
                        whileTap={{ scale: 0.92 }}
                        transition={springs.snappy}
                      >
                        {model.trigger_kind.eq('none').branch(
                          <Tooltip content="Clear query">
                            <KitButton
                              data-testid="spark-clear-btn"
                              variant="ghost"
                              size="icon"
                              className={ICON_BTN}
                              onClick={batch(
                                actions.setQuery(''),
                                focus('spark-query'),
                              )}
                            >
                              <XIcon className={`size-3.5 ${MUTED_ICON}`} />
                            </KitButton>
                          </Tooltip>,
                          <Tooltip content="Clear trigger">
                            <KitButton
                              data-testid="spark-clear-trigger-btn"
                              variant="ghost"
                              size="icon"
                              className={ICON_BTN}
                              onClick={batch(
                                actions.clearTrigger,
                                focus('spark-query'),
                              )}
                            >
                              <XIcon className={`size-3.5 ${MUTED_ICON}`} />
                            </KitButton>
                          </Tooltip>,
                        )}
                      </Motion>,
                    )}

                  <Motion
                    whileHover={{ scale: 1.07 }}
                    whileTap={{ scale: 0.92 }}
                    transition={springs.snappy}
                  >
                    <Tooltip content="Settings (⌘,)">
                      <KitButton
                        data-testid="spark-settings-btn"
                        variant="ghost"
                        size="icon"
                        data-active={model.show_settings}
                        className={ICON_BTN}
                        onClick={actions.toggleSettings}
                      >
                        <GearSixIcon className={`size-4 ${INK_ICON}`} />
                      </KitButton>
                    </Tooltip>
                  </Motion>
                </Row>
              </Container>

              <KitDivider />

              {model.items.isEmpty().branch(
                <Column class="w-full h-full px-6 py-10 gap-2">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                  >
                    {model.query
                      .isEmpty()
                      .and(model.searching.not())
                      .select(
                        'Spark',
                        model.searching.select(
                          'Searching…',
                          'No matching results',
                        ),
                      )}
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    {model.query
                      .isEmpty()
                      .select(
                        'Search apps, files, math, or type gg · ddg · gpt · gh · cb · /',
                        'Try gg, ddg, gpt, gh, em, dev, tr, cb, or /',
                      )}
                  </Text>
                </Column>,
                <Row class="w-full h-full gap-0 overflow-hidden">
                  {showSplitPreview.branch(
                    <Container class="w-[332px] h-full overflow-hidden">
                      {resultsScroll(backgroundScrollEnabled, () =>
                        model.items.each(
                          (item, idx) =>
                            resultRow(
                              item,
                              idx,
                              'w-full gap-2.5 items-center overflow-hidden',
                              'text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5] data-[active]:text-[#005cd4] dark:data-[active]:text-[#8ec4ff]',
                            ),
                          { key: item => item.id },
                        ),
                      )}
                    </Container>,
                    <Container class="w-full h-full overflow-hidden">
                      {resultsScroll(backgroundScrollEnabled, () =>
                        model.items.each(
                          (item, idx) =>
                            resultRow(
                              item,
                              idx,
                              'w-full gap-3 items-center overflow-hidden',
                              'text-[14px] font-medium text-[#0d0e10] dark:text-[#f2f3f5] data-[active]:text-[#005cd4] dark:data-[active]:text-[#8ec4ff]',
                            ),
                          { key: item => item.id },
                        ),
                      )}
                    </Container>,
                  )}

                  {showSplitPreview.branch(
                    <Row class="w-[448px] h-full gap-0 overflow-hidden">
                      <Container class="w-[1px] h-full bg-[#151618]/8 dark:bg-white/10" />
                      <Container
                        data-testid="spark-preview-pane"
                        class="w-[447px] h-full overflow-hidden bg-white/24 dark:bg-white/[0.025]"
                      >
                        <Column class="w-full h-full">
                          <Container class="w-full px-4 py-2.5">
                            <Row class="w-full gap-2.5 items-center overflow-hidden">
                              {fileTypeIcon(
                                model.preview_icon_category,
                                'size-4',
                              )}
                              <Column class="gap-0 overflow-hidden">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[13px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  {model.preview_name
                                    .isEmpty()
                                    .select('Preview', model.preview_name)}
                                </Text>
                                <Text
                                  style={{ fontFamily: geist }}
                                  class={HINT}
                                >
                                  {model.preview_loading.select(
                                    'Loading preview…',
                                    model.preview_summary,
                                  )}
                                </Text>
                              </Column>
                              <Spacer />
                              {model.can_quick_look.branch(
                                <KitButton
                                  variant="ghost"
                                  data-testid="spark-quicklook-btn"
                                  className="px-2 py-0.5 rounded-full"
                                  onClick={actions.quickLookSelected}
                                >
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[10px] font-semibold text-[#005cd4] dark:text-[#8ec4ff]"
                                  >
                                    Quick Look · ⌘Y
                                  </Text>
                                </KitButton>,
                              )}
                              {model.preview_kind
                                .eq('pdf')
                                .and(model.preview_page_count.gt(0))
                                .branch(
                                  <Row class="gap-0.5 items-center">
                                    <KitButton
                                      variant="ghost"
                                      data-testid="spark-preview-prev"
                                      className="px-1.5 py-0.5"
                                      onClick={actions.prevPreviewPage}
                                    >
                                      <Text
                                        style={{ fontFamily: geist }}
                                        class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                      >
                                        ‹
                                      </Text>
                                    </KitButton>
                                    <Text
                                      style={{ fontFamily: geist }}
                                      class="text-[10px] font-medium text-[#5a5c60] dark:text-[#97989b]"
                                    >
                                      Page {model.preview_page} /{' '}
                                      {model.preview_page_count}
                                    </Text>
                                    <KitButton
                                      variant="ghost"
                                      data-testid="spark-preview-next"
                                      className="px-1.5 py-0.5"
                                      onClick={actions.nextPreviewPage}
                                    >
                                      <Text
                                        style={{ fontFamily: geist }}
                                        class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                      >
                                        ›
                                      </Text>
                                    </KitButton>
                                  </Row>,
                                )}
                              {model.preview_language
                                .isEmpty()
                                .not()
                                .branch(
                                  <KitBadge
                                    variant="accent"
                                    className="px-2 py-0.5 text-[10px]"
                                  >
                                    {model.preview_language}
                                  </KitBadge>,
                                )}
                            </Row>
                          </Container>

                          <KitDivider />

                          {backgroundScroll(
                            backgroundScrollEnabled,
                            'spark-preview-body',
                            'w-full h-full',
                            () =>
                              model.preview_kind.eq('directory').branch(
                                model.preview_entries.isEmpty().branch(
                                  <Column class="w-full px-4 py-6">
                                    <Text
                                      style={{ fontFamily: geist }}
                                      class={HINT}
                                    >
                                      Empty directory
                                    </Text>
                                  </Column>,
                                  <Column class="w-full px-2.5 py-2 gap-0.5">
                                    {model.preview_entries.each(
                                      entry =>
                                        entry.is_dir.branch(
                                          <KitButton
                                            variant="ghost"
                                            className={PREVIEW_ROW_CLS}
                                            onClick={actions.openPreviewDir(
                                              entry.path,
                                            )}
                                          >
                                            <Row class="w-full gap-2 items-center overflow-hidden">
                                              {fileTypeIcon(
                                                entry.icon_category,
                                                'size-3.5',
                                              )}
                                              <Text
                                                style={{ fontFamily: geist }}
                                                class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                              >
                                                {entry.name}
                                              </Text>
                                              <Spacer />
                                              <Text
                                                style={{
                                                  fontFamily: geistMono,
                                                }}
                                                class="text-[11px] text-[#5a5c60] dark:text-[#97989b]"
                                              >
                                                {entry.meta}
                                              </Text>
                                            </Row>
                                          </KitButton>,
                                          <KitButton
                                            variant="ghost"
                                            className={PREVIEW_ROW_CLS}
                                            onClick={actions.previewSpecificFile(
                                              entry.path,
                                            )}
                                          >
                                            <Row class="w-full gap-2 items-center overflow-hidden">
                                              {fileTypeIcon(
                                                entry.icon_category,
                                                'size-3.5',
                                              )}
                                              <Text
                                                style={{ fontFamily: geist }}
                                                class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                              >
                                                {entry.name}
                                              </Text>
                                              <Spacer />
                                              <Text
                                                style={{
                                                  fontFamily: geistMono,
                                                }}
                                                class="text-[11px] text-[#5a5c60] dark:text-[#97989b]"
                                              >
                                                {entry.meta}
                                              </Text>
                                            </Row>
                                          </KitButton>,
                                        ),
                                      { key: entry => entry.path },
                                    )}
                                  </Column>,
                                ),
                                model.preview_kind.eq('archive').branch(
                                  <Column class="w-full px-2.5 py-2 gap-0.5">
                                    {model.preview_entries.isEmpty().branch(
                                      <Text
                                        style={{ fontFamily: geist }}
                                        class={HINT}
                                      >
                                        Empty archive
                                      </Text>,
                                      model.preview_entries.each(
                                        entry => (
                                          <Container class="w-full px-2 py-1.5 rounded-lg">
                                            <Row class="w-full gap-2 items-center overflow-hidden">
                                              {fileTypeIcon(
                                                entry.icon_category,
                                                'size-3.5',
                                              )}
                                              <Text
                                                style={{ fontFamily: geist }}
                                                class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                              >
                                                {entry.name}
                                              </Text>
                                              <Spacer />
                                              <Text
                                                style={{
                                                  fontFamily: geistMono,
                                                }}
                                                class="text-[11px] text-[#5a5c60] dark:text-[#97989b]"
                                              >
                                                {entry.meta}
                                              </Text>
                                            </Row>
                                          </Container>
                                        ),
                                        { key: entry => entry.path },
                                      ),
                                    )}
                                  </Column>,
                                  showRichPreview.branch(
                                    <Column class="w-full px-4 py-3 gap-2">
                                      <Container class="w-full overflow-hidden rounded-xl">
                                        <Image
                                          filePath={model.preview_image_path}
                                          contentFit="contain"
                                          className="w-full h-[260px]"
                                        />
                                      </Container>
                                      <Row class="gap-1.5 items-center">
                                        {model.preview_width
                                          .gt(0)
                                          .and(model.preview_height.gt(0))
                                          .branch(
                                            <KitBadge
                                              variant="outline"
                                              className="px-2 py-0.5 text-[10px]"
                                            >
                                              {model.preview_width} ×{' '}
                                              {model.preview_height}
                                            </KitBadge>,
                                          )}
                                        {model.preview_duration_label
                                          .isEmpty()
                                          .not()
                                          .branch(
                                            <KitBadge
                                              variant="outline"
                                              className="px-2 py-0.5 text-[10px]"
                                            >
                                              {model.preview_duration_label}
                                            </KitBadge>,
                                          )}
                                      </Row>
                                      {model.preview_markdown
                                        .isEmpty()
                                        .not()
                                        .branch(
                                          <GpuiMarkdown
                                            id="spark-preview-ocr"
                                            data-testid="spark-preview-ocr"
                                            source={model.preview_markdown}
                                            selectable
                                            class="w-full text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                                          />,
                                        )}
                                    </Column>,
                                    model.preview_markdown
                                      .isEmpty()
                                      .not()
                                      .branch(
                                        <Container class="w-full px-4 py-3">
                                          <GpuiMarkdown
                                            id="spark-code-preview"
                                            data-testid="spark-code-preview"
                                            source={model.preview_markdown}
                                            selectable
                                            class="w-full text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                                          />
                                        </Container>,
                                        <Column class="w-full px-4 py-6 gap-1.5">
                                          <Text
                                            style={{ fontFamily: geist }}
                                            class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                          >
                                            {model.preview_summary
                                              .isEmpty()
                                              .select(
                                                'No text preview',
                                                model.preview_summary,
                                              )}
                                          </Text>
                                          <Text
                                            style={{ fontFamily: geistMono }}
                                            class={HINT}
                                          >
                                            {model.preview_path}
                                          </Text>
                                        </Column>,
                                      ),
                                  ),
                                ),
                              ),
                          )}

                          {model.preview_kind.eq('archive').branch(
                            <Container class="w-full px-4 py-1.5 border-t border-[#151618]/8 dark:border-white/10">
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[11px] font-medium text-[#5a5c60] dark:text-[#97989b]"
                              >
                                {model.preview_summary}
                              </Text>
                            </Container>,
                          )}

                          {model.preview_truncated.branch(
                            <Container class="w-full px-4 py-1.5 bg-[#006cec]/8 dark:bg-[#1e89fd]/12">
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[10px] font-medium text-[#005cd4] dark:text-[#8ec4ff]"
                              >
                                Preview truncated · Press Enter to open full
                                item
                              </Text>
                            </Container>,
                          )}
                        </Column>
                      </Container>
                    </Row>,
                  )}
                </Row>,
              )}

              <Motion
                when={model.selected_path.isEmpty().not()}
                unmountOnExit
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: 4 }}
                transition={springs.snappy}
              >
                <Container
                  data-testid="spark-path-bar"
                  class="w-full px-3 py-1"
                >
                  <Row class="w-full gap-1.5 items-center overflow-hidden">
                    <FolderOpenIcon className="size-3.5 text-[#c46a00] dark:text-[#f5a756]" />
                    <Row class="gap-0.5 items-center overflow-hidden">
                      {model.path_breadcrumbs.each(
                        (seg, idx) => (
                          <Row class="gap-0.5 items-center">
                            {idx
                              .gt(0)
                              .branch(
                                <CaretRightIcon className="size-3 text-[#8b8e95] dark:text-[#6f737b]" />,
                              )}
                            {seg.path.isEmpty().branch(
                              <Container class="px-1">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[11px] font-medium text-[#8b8e95] dark:text-[#6f737b]"
                                >
                                  {seg.label}
                                </Text>
                              </Container>,
                              <Button
                                data-testid="spark-path-crumb"
                                class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/6 dark:hover:bg-white/10"
                                onClick={actions.openBreadcrumbPath(seg.path)}
                              >
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[11px] font-medium text-[#3f4248] dark:text-[#c7cad1]"
                                >
                                  {seg.label}
                                </Text>
                              </Button>,
                            )}
                          </Row>
                        ),
                        { key: seg => seg.label.concat(seg.path) },
                      )}
                    </Row>
                  </Row>
                </Container>
              </Motion>

              <KitDivider />
              <GlassStatusBar className="px-4 py-2">
                <Container class="overflow-hidden">
                  {model.status_toast.isEmpty().branch(
                    model.searching.branch(
                      <Text style={{ fontFamily: geist }} class={HINT}>
                        Searching…
                      </Text>,
                      model.items.isEmpty().branch(
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          Search apps, files, or gg · ddg · /
                        </Text>,
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {model.items.len()} results
                        </Text>,
                      ),
                    ),
                    <Text
                      data-testid="spark-status"
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium text-[#0d0e10] dark:text-[#e4e6eb]"
                    >
                      {model.status_toast}
                    </Text>,
                  )}
                </Container>
                <Spacer />
                <Row class="gap-1.5 items-center">
                  {model.selected_actions.each(
                    (action, idx) =>
                      idx
                        .eq(0)
                        .branch(
                          secondaryChip(
                            action,
                            'spark-secondary-1',
                            '⌥1',
                            actions.activateSecondary(0),
                          ),
                          idx
                            .eq(1)
                            .branch(
                              secondaryChip(
                                action,
                                'spark-secondary-2',
                                '⌥2',
                                actions.activateSecondary(1),
                              ),
                              idx
                                .eq(2)
                                .branch(
                                  secondaryChip(
                                    action,
                                    'spark-secondary-3',
                                    '⌥3',
                                    actions.activateSecondary(2),
                                  ),
                                  idx
                                    .eq(3)
                                    .branch(
                                      secondaryChip(
                                        action,
                                        'spark-secondary-4',
                                        '⌥4',
                                        actions.activateSecondary(3),
                                      ),
                                      secondaryChip(
                                        action,
                                        'spark-secondary-5',
                                        '⌥5',
                                        actions.activateSecondary(4),
                                      ),
                                    ),
                                ),
                            ),
                        ),
                    { key: action => action.id.concat(action.letter) },
                  )}
                  {model.selected_can_preview
                    .and(model.can_preview_right)
                    .branch(
                      <Button
                        data-testid="spark-preview-btn"
                        class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
                        onClick={actions.previewSelected}
                      >
                        {footerHint('Preview', '→')}
                      </Button>,
                    )}
                  {model.can_drill_right
                    .and(model.selected_path.isEmpty().not())
                    .and(
                      model.selected_kind
                        .eq('folder')
                        .or(model.selected_kind.eq('directory')),
                    )
                    .branch(
                      <Button
                        data-testid="spark-browse-btn"
                        class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
                        onClick={actions.drillIntoSelected}
                      >
                        {footerHint('Browse', '→')}
                      </Button>,
                    )}
                  {model.can_drill_right
                    .and(model.selected_path.isEmpty())
                    .branch(
                      <Button
                        data-testid="spark-drill-btn"
                        class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
                        onClick={actions.drillIntoSelected}
                      >
                        {footerHint('Drill', '→')}
                      </Button>,
                    )}
                  {model.selected_can_preview
                    .and(model.preview_open)
                    .and(model.can_preview_right.not())
                    .and(model.trigger_kind.eq('files').not())
                    .and(model.selected_kind.eq('file'))
                    .branch(
                      <Button
                        data-testid="spark-close-preview-btn"
                        class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
                        onClick={actions.stepBack}
                      >
                        {footerHint('Close', '←')}
                      </Button>,
                    )}
                  {model.selected_primary_label.isEmpty().branch(
                    <Button
                      data-testid="spark-status-settings"
                      class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
                      onClick={actions.toggleSettings}
                    >
                      {footerHint('Settings', '⌘,')}
                    </Button>,
                  )}
                </Row>
              </GlassStatusBar>
            </Column>
          </GpuiGlass>
        </Motion>
      </Button>

      {model.show_snippet_fill.branch(
        <Container class="w-full h-full bg-[#0d0e10]/45 items-center content-center">
          <Container
            data-testid="spark-snippet-fill"
            class="w-[460px] p-4 rounded-2xl bg-[#f8f9fb]/96 dark:bg-[#14161c]/96 border border-[#151618]/10 dark:border-white/12 shadow-2xl"
          >
            <Column class="w-full gap-3">
              <Row class="w-full items-center">
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[14px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {model.snippet_fill_name}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#8b8e95]"
                >
                  Tab / ⇧Tab switch · ↵ copy · Esc cancel
                </Text>
              </Row>
              <Container
                data-testid="spark-snippet-preview"
                class="w-full px-3 py-2 rounded-xl bg-[#f1f4f7]/90 dark:bg-white/6 border border-[#151618]/10 dark:border-white/12"
              >
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {model.snippet_fill_preview}
                </Text>
              </Container>
              {model.snippet_fill_count.gt(0).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_0}
                  </Text>
                  <KitInput
                    id="spark-snip-0"
                    value={model.snip_value_0}
                    onChange={actions.setSnip0}
                    onSubmit={actions.submitSnippetFill}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(1).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_1}
                  </Text>
                  <KitInput
                    id="spark-snip-1"
                    value={model.snip_value_1}
                    onChange={actions.setSnip1}
                    onSubmit={actions.submitSnippetFill}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(2).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_2}
                  </Text>
                  <KitInput
                    id="spark-snip-2"
                    value={model.snip_value_2}
                    onChange={actions.setSnip2}
                    onSubmit={actions.submitSnippetFill}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(3).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_3}
                  </Text>
                  <KitInput
                    id="spark-snip-3"
                    value={model.snip_value_3}
                    onChange={actions.setSnip3}
                    onSubmit={actions.submitSnippetFill}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(4).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_4}
                  </Text>
                  <KitInput
                    id="spark-snip-4"
                    value={model.snip_value_4}
                    onChange={actions.setSnip4}
                    onSubmit={actions.submitSnippetFill}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(5).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_5}
                  </Text>
                  <KitInput
                    id="spark-snip-5"
                    value={model.snip_value_5}
                    onChange={actions.setSnip5}
                    onSubmit={actions.submitSnippetFill}
                    className={FIELD}
                  />
                </Column>,
              )}
            </Column>
          </Container>
        </Container>,
      )}

      {model.show_cheatsheet.branch(
        <Container class="w-full h-full bg-[#0d0e10]/45 items-center content-center">
          <Container
            data-testid="spark-cheatsheet"
            class="w-[460px] p-4 rounded-2xl bg-[#f8f9fb]/96 dark:bg-[#14161c]/96 border border-[#151618]/10 dark:border-white/12 shadow-2xl"
          >
            <Column class="w-full gap-3">
              <Row class="w-full items-center">
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[14px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  Vim / Leap
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#8b8e95]"
                >
                  Shift+/
                </Text>
              </Row>
              <Row class="w-full gap-4 items-start">
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-semibold text-[#b45309] dark:text-[#fbbf24]"
                  >
                    Normal
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    i / Insert
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    1–9 Jump in view
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    a s d f g Footer actions
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    j k Down / up
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    h l Back / preview
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    0 G First / last
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+f b Page
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+d u Half page
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+o i Jump list
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Space Preview · y Yank
                  </Text>
                </Column>
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-semibold text-[#005cd4] dark:text-[#8ec4ff]"
                  >
                    Insert
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+[ Normal
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+n j Down
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+p k Up
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+u Clear query
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Esc Normal, then hide
                  </Text>
                </Column>
              </Row>
            </Column>
          </Container>
        </Container>,
      )}

      {/* macOS 26 Liquid Glass settings window */}
      <Modal
        open={model.show_settings}
        onClose={batch(actions.handleEscape, focus('spark-query'))}
        backdropClass="w-full h-full bg-[#0d0e10]/38 dark:bg-black/58 items-center content-center"
        cardClass="w-[710px] h-[476px]"
      >
        <Motion
          initial={{ y: 10, scale: 0.975, opacity: 0 }}
          animate={{ y: 0, scale: 1, opacity: 1 }}
          transition={springs.modal}
        >
          <GpuiGlass
            variant="sheet"
            data-testid="spark-settings-overlay"
            class="w-[710px] h-[476px] rounded-xl overflow-hidden bg-[#f8f9fb]/94 dark:bg-[#121418]/96 border border-[#aab3b9]/50 dark:border-white/12 shadow-2xl"
          >
            <Row class="w-full h-[476px]">
              <Container class="w-[176px] h-[476px] bg-[#f1f4f7] dark:bg-[#0c0f10]">
                <Column class="w-[176px] h-[476px] px-3 py-3">
                  <Column class="w-full gap-4">
                    <Row class="w-full gap-2.5 px-1.5 items-center">
                      <Container class="w-7 h-7 rounded-lg bg-[#0059c5] items-center content-center shadow-sm">
                        <LightningIcon
                          weight="fill"
                          className="size-4 text-[#f7f7ff]"
                        />
                      </Container>
                      <Column class="gap-0">
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[13px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                        >
                          Spark
                        </Text>
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[11px] text-[#586065] dark:text-[#9b9d9f]"
                        >
                          Settings
                        </Text>
                      </Column>
                    </Row>
                    <Column class="w-full gap-0.5">
                      {settingsNav(
                        'spark-tab-general',
                        settingsTab.eq('general'),
                        setSettingsTab('general'),
                        toneIcon(
                          settingsTab.eq('general'),
                          'size-4 text-[#586065] dark:text-[#b4b7be]',
                          'size-4 text-[#0059c5] dark:text-[#8ec4ff]',
                          className => (
                            <SlidersHorizontalIcon className={className} />
                          ),
                        ),
                        'General',
                      )}
                      {settingsNav(
                        'spark-tab-hotkeys',
                        settingsTab.eq('hotkeys'),
                        setSettingsTab('hotkeys'),
                        toneIcon(
                          settingsTab.eq('hotkeys'),
                          'size-4 text-[#586065] dark:text-[#b4b7be]',
                          'size-4 text-[#0059c5] dark:text-[#8ec4ff]',
                          className => <KeyboardIcon className={className} />,
                        ),
                        'Hotkeys',
                      )}
                      {settingsNav(
                        'spark-tab-plugins',
                        settingsTab.eq('plugins'),
                        setSettingsTab('plugins'),
                        toneIcon(
                          settingsTab.eq('plugins'),
                          'size-4 text-[#586065] dark:text-[#b4b7be]',
                          'size-4 text-[#0059c5] dark:text-[#8ec4ff]',
                          className => <PlugIcon className={className} />,
                        ),
                        'Plugins',
                        model.plugins.len(),
                      )}
                      {settingsNav(
                        'spark-tab-snippets',
                        settingsTab.eq('snippets'),
                        setSettingsTab('snippets'),
                        toneIcon(
                          settingsTab.eq('snippets'),
                          'size-4 text-[#586065] dark:text-[#b4b7be]',
                          'size-4 text-[#0059c5] dark:text-[#8ec4ff]',
                          className => <CodeIcon className={className} />,
                        ),
                        'Snippets',
                        model.snippets.len(),
                      )}
                    </Column>
                  </Column>
                  <Spacer />
                  <Row class="w-full gap-1.5 px-1.5 py-1 items-center">
                    <CheckCircleIcon
                      weight="fill"
                      className="size-3.5 text-[#0059c5] dark:text-[#8ec4ff]"
                    />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[10px] text-[#586065] dark:text-[#9b9d9f]"
                    >
                      Auto-saved · Esc
                    </Text>
                  </Row>
                </Column>
              </Container>
              <Container class="w-px h-[476px] bg-[#aab3b9]/70 dark:bg-white/12" />
              <Container class="w-[533px] h-[476px] bg-[#f8f9fb]/80 dark:bg-[#14161a]/80">
                <Column class="w-[533px] h-[476px]">
                  <Container class="w-full h-[68px] px-5 border-b border-[#151618]/8 dark:border-white/8">
                    <Row class="w-full h-full items-center gap-3">
                      <Column class="gap-0.5">
                        <Show when={settingsTab.eq('general')}>
                          <Text
                            style={{ fontFamily: geist }}
                            class="text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                          >
                            General
                          </Text>
                          <Text style={{ fontFamily: geist }} class={HINT}>
                            Appearance, integrations, and local app indexing
                          </Text>
                        </Show>
                        <Show when={settingsTab.eq('hotkeys')}>
                          <Text
                            style={{ fontFamily: geist }}
                            class="text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                          >
                            Hotkeys
                          </Text>
                          <Text style={{ fontFamily: geist }} class={HINT}>
                            Global summon shortcut and direct plugin triggers
                          </Text>
                        </Show>
                        <Show when={settingsTab.eq('plugins')}>
                          <Text
                            style={{ fontFamily: geist }}
                            class="text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                          >
                            Plugins
                          </Text>
                          <Text style={{ fontFamily: geist }} class={HINT}>
                            Enable capabilities and choose which browsers Spark
                            indexes
                          </Text>
                        </Show>
                        <Show when={settingsTab.eq('snippets')}>
                          <Text
                            style={{ fontFamily: geist }}
                            class="text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                          >
                            Snippets
                          </Text>
                          <Text style={{ fontFamily: geist }} class={HINT}>
                            Create reusable text templates triggered via snip
                          </Text>
                        </Show>
                      </Column>
                      <Spacer />
                      <Row class="gap-2 items-center">
                        {settingsTab.eq('snippets').branch(
                          <KitButton
                            variant="glass"
                            size="sm"
                            onClick={actions.openSnippetsFile}
                          >
                            <Row class="gap-1.5 items-center">
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[12px] font-medium"
                              >
                                Open JSON
                              </Text>
                              <ArrowSquareOutIcon
                                className={`size-3.5 ${MUTED_ICON}`}
                              />
                            </Row>
                          </KitButton>,
                        )}
                        <KitButton
                          data-testid="spark-settings-close-btn"
                          variant="ghost"
                          size="icon"
                          className="w-7 h-7 rounded-full bg-[#e2e9ee] dark:bg-white/8 items-center content-center"
                          onClick={batch(
                            actions.handleEscape,
                            focus('spark-query'),
                          )}
                        >
                          <XIcon className={`size-3.5 ${INK_ICON}`} />
                        </KitButton>
                      </Row>
                    </Row>
                  </Container>

                  <Container class="w-full h-[360px]">
                    <ScrollArea class="w-full h-full">
                      <Column class="w-full px-5 py-3.5 gap-3">
                        <Show when={settingsTab.eq('general')}>
                          <Container class={SETTINGS_CARD}>
                            <Row class="w-full gap-3 items-center">
                              <Column class="gap-0.5">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  Theme
                                </Text>
                                <Text
                                  style={{ fontFamily: geist }}
                                  class={HINT}
                                >
                                  Match macOS or lock a theme
                                </Text>
                              </Column>
                              <Spacer />
                              <Container class="p-0.5 rounded-lg bg-[#e2e9ee]/80 dark:bg-white/8 border border-[#151618]/8 dark:border-white/10">
                                <Row class="items-center">
                                  <Button
                                    data-testid="spark-theme-light"
                                    data-active={theme.isLight}
                                    class={SETTINGS_SEG}
                                    onClick={theme.set('light')}
                                  >
                                    <Row class="gap-1.5 items-center">
                                      <SunIcon className="size-3.5 text-[#D97706] dark:text-[#FBBF24]" />
                                      <Text
                                        style={{ fontFamily: geist }}
                                        class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                      >
                                        Light
                                      </Text>
                                    </Row>
                                  </Button>
                                  <Button
                                    data-testid="spark-theme-dark"
                                    data-active={theme.isDark}
                                    class={SETTINGS_SEG}
                                    onClick={theme.set('dark')}
                                  >
                                    <Row class="gap-1.5 items-center">
                                      <MoonIcon className="size-3.5 text-[#6d5efc] dark:text-[#a78bfa]" />
                                      <Text
                                        style={{ fontFamily: geist }}
                                        class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                      >
                                        Dark
                                      </Text>
                                    </Row>
                                  </Button>
                                  <Button
                                    data-testid="spark-theme-system"
                                    data-active={theme.isSystem}
                                    class={SETTINGS_SEG}
                                    onClick={theme.set('system')}
                                  >
                                    <Row class="gap-1.5 items-center">
                                      <MonitorIcon className="size-3.5 text-[#1d2025] dark:text-[#e6e8ee]" />
                                      <Text
                                        style={{ fontFamily: geist }}
                                        class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                      >
                                        System
                                      </Text>
                                    </Row>
                                  </Button>
                                </Row>
                              </Container>
                            </Row>
                          </Container>

                          <Container class={SETTINGS_CARD}>
                            <Row class="w-full gap-3 items-center">
                              <Column class="gap-0.5">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  Vim / Leap Mode
                                </Text>
                                <Text
                                  style={{ fontFamily: geist }}
                                  class={HINT}
                                >
                                  Home-row jumps, Vim motion, and Emacs insert
                                  keys
                                </Text>
                              </Column>
                              <Spacer />
                              {settingToggle(
                                model.vim_mode,
                                actions.toggleVimMode,
                                'spark-vim-mode-on',
                                'spark-vim-mode-off',
                              )}
                            </Row>
                          </Container>

                          <Container class={SETTINGS_CARD}>
                            <Column class="w-full gap-2.5">
                              <Row class="w-full items-center">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  GitHub Personal Access Token
                                </Text>
                                <Spacer />
                                {model.github_token_saved.branch(
                                  <Row class="gap-1 items-center">
                                    <CheckCircleIcon
                                      weight="fill"
                                      className="size-3.5 text-[#1e8241] dark:text-[#67cc82]"
                                    />
                                    <Text
                                      style={{ fontFamily: geist }}
                                      class="text-[11px] font-medium text-[#1e8241] dark:text-[#67cc82]"
                                    >
                                      Saved
                                    </Text>
                                  </Row>,
                                )}
                              </Row>
                              <Row class="w-full gap-2 items-center">
                                <KitInput
                                  id="github-token"
                                  placeholder="ghp_…"
                                  value={tokenDraft}
                                  onChange={setTokenDraft}
                                  secure
                                  className="w-[360px] text-[12px]"
                                />
                                <KitButton
                                  variant="primary"
                                  size="sm"
                                  onClick={actions.saveGithubToken(tokenDraft)}
                                >
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[12px] font-medium text-white"
                                  >
                                    Save
                                  </Text>
                                </KitButton>
                              </Row>
                              <Text style={{ fontFamily: geist }} class={HINT}>
                                Increases API rate limits for the gh trigger.
                              </Text>
                            </Column>
                          </Container>

                          <Container class={SETTINGS_CARD}>
                            <Row class="w-full gap-3 items-center">
                              <Column class="gap-0.5">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  Application Index
                                </Text>
                                <Text
                                  style={{ fontFamily: geist }}
                                  class={HINT}
                                >
                                  Rescan installed apps and macOS system
                                  preferences
                                </Text>
                              </Column>
                              <Spacer />
                              <KitButton
                                variant="glass"
                                size="sm"
                                onClick={actions.reloadIndex}
                              >
                                <Row class="gap-1.5 items-center">
                                  <ArrowClockwiseIcon
                                    className={`size-3.5 ${INK_ICON}`}
                                  />
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[12px] font-medium"
                                  >
                                    Reload Index
                                  </Text>
                                </Row>
                              </KitButton>
                            </Row>
                          </Container>
                        </Show>

                        <Show when={settingsTab.eq('hotkeys')}>
                          {model.spotlight_conflict.branch(
                            <Container class="w-full px-3 py-2 rounded-xl bg-[#ed8100]/12 border border-[#ed8100]/28">
                              <Row class="w-full gap-2 items-center">
                                <WarningCircleIcon className="size-4 text-[#c46a00] dark:text-[#f5a756]" />
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[12px] text-[#8a4b00] dark:text-[#f5a756]"
                                >
                                  Cmd+Space still belongs to macOS Spotlight or
                                  Input Sources.
                                </Text>
                              </Row>
                            </Container>,
                          )}
                          <Container class={SETTINGS_CARD}>
                            <Column class="w-full gap-2.5">
                              <Row class="w-full gap-2 items-center">
                                <Column class="gap-0.5">
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                  >
                                    Replace macOS Spotlight
                                  </Text>
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class={HINT}
                                  >
                                    Bind Spark directly to Cmd+Space for instant
                                    system-wide launch
                                  </Text>
                                </Column>
                                <Spacer />
                                {model.spotlight_disabled_by_spark.branch(
                                  <Container class="px-2.5 py-0.5 rounded-full bg-[#27a453]/12 border border-[#27a453]/28">
                                    <Text
                                      style={{ fontFamily: geist }}
                                      class="text-[11px] font-medium text-[#1e8241] dark:text-[#67cc82]"
                                    >
                                      Spotlight disabled
                                    </Text>
                                  </Container>,
                                  <Container class="px-2.5 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10">
                                    <Text
                                      style={{ fontFamily: geist }}
                                      class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                                    >
                                      Spotlight active
                                    </Text>
                                  </Container>,
                                )}
                              </Row>
                              <Row class="w-full gap-2 items-center">
                                <KitButton
                                  variant="glass"
                                  size="sm"
                                  onClick={actions.openKeyboardSettings}
                                >
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[12px] font-medium"
                                  >
                                    Keyboard Settings
                                  </Text>
                                </KitButton>
                                <KitButton
                                  variant="primary"
                                  size="sm"
                                  onClick={
                                    actions.disableSpotlightAndBindCmdSpace
                                  }
                                >
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[12px] font-medium text-white"
                                  >
                                    Use Cmd+Space
                                  </Text>
                                </KitButton>
                                <Spacer />
                                <KitButton
                                  variant="ghost"
                                  size="sm"
                                  onClick={actions.restoreSpotlightHotkey}
                                >
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[12px] font-medium"
                                  >
                                    Restore Spotlight
                                  </Text>
                                </KitButton>
                              </Row>
                            </Column>
                          </Container>

                          <Container class={SETTINGS_CARD}>
                            <Column class="w-full gap-2.5">
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                              >
                                Keep Spotlight &amp; Bind Custom Hotkey
                              </Text>
                              <Text style={{ fontFamily: geist }} class={HINT}>
                                Choose an alternative global shortcut if you
                                prefer keeping Spotlight active
                              </Text>
                              <Container class="w-full p-1 rounded-lg bg-[#e2e9ee]/80 dark:bg-white/8 border border-[#151618]/8 dark:border-white/10">
                                <Row class="w-full gap-1 items-center">
                                  <Button
                                    data-active={model.active_hotkey.eq(
                                      'Alt+Space',
                                    )}
                                    class={`w-[148px] py-1 rounded-md ${SETTINGS_SEG}`}
                                    onClick={actions.chooseCustomHotkey(
                                      'Alt+Space',
                                    )}
                                  >
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                    >
                                      Alt+Space
                                    </Text>
                                  </Button>
                                  <Button
                                    data-active={model.active_hotkey.eq(
                                      'Ctrl+Space',
                                    )}
                                    class={`w-[148px] py-1 rounded-md ${SETTINGS_SEG}`}
                                    onClick={actions.chooseCustomHotkey(
                                      'Ctrl+Space',
                                    )}
                                  >
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                    >
                                      Ctrl+Space
                                    </Text>
                                  </Button>
                                  <Button
                                    data-active={model.active_hotkey.eq(
                                      'Cmd+Shift+Space',
                                    )}
                                    class={`w-[148px] py-1 rounded-md ${SETTINGS_SEG}`}
                                    onClick={actions.chooseCustomHotkey(
                                      'Cmd+Shift+Space',
                                    )}
                                  >
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class="text-[11px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                    >
                                      Cmd+Shift+Space
                                    </Text>
                                  </Button>
                                </Row>
                              </Container>
                            </Column>
                          </Container>

                          <Container class={SETTINGS_CARD}>
                            <Column class="w-full gap-2">
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                              >
                                Plugin Direct Hotkeys
                              </Text>
                              <Text style={{ fontFamily: geist }} class={HINT}>
                                Jump directly into a trigger from anywhere
                              </Text>
                              <Column class="w-full">
                                {model.plugin_hotkeys.each(
                                  binding => (
                                    <Container class="w-full py-2 border-b border-[#151618]/8 dark:border-white/8">
                                      <Row class="w-full gap-2 items-center">
                                        <Text
                                          style={{ fontFamily: geist }}
                                          class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                        >
                                          {binding.label}
                                        </Text>
                                        <Container class="px-2 py-0.5 rounded-md bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10">
                                          <Text
                                            style={{ fontFamily: geistMono }}
                                            class="text-[11px] text-[#586065] dark:text-[#c7cad1]"
                                          >
                                            {binding.shortcut} ·{' '}
                                            {binding.trigger}
                                          </Text>
                                        </Container>
                                        <Spacer />
                                        {settingToggle(
                                          binding.enabled,
                                          actions.togglePluginHotkey(
                                            binding.plugin_id,
                                          ),
                                          'spark-hotkey-enabled',
                                          'spark-hotkey-disabled',
                                        )}
                                      </Row>
                                    </Container>
                                  ),
                                  { key: binding => binding.plugin_id },
                                )}
                              </Column>
                            </Column>
                          </Container>
                        </Show>

                        <Show when={settingsTab.eq('plugins')}>
                          <Container class="p-0.5 rounded-lg bg-[#e2e9ee]/80 dark:bg-white/8 border border-[#151618]/8 dark:border-white/10">
                            <Row class="items-center">
                              <Button
                                data-active={pluginFilter.eq('all')}
                                class={SETTINGS_SEG}
                                onClick={setPluginFilter('all')}
                              >
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[11px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  All
                                </Text>
                              </Button>
                              <Button
                                data-active={pluginFilter.eq('core')}
                                class={SETTINGS_SEG}
                                onClick={setPluginFilter('core')}
                              >
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[11px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  Core
                                </Text>
                              </Button>
                              <Button
                                data-active={pluginFilter.eq('builtin')}
                                class={SETTINGS_SEG}
                                onClick={setPluginFilter('builtin')}
                              >
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[11px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  Built-in
                                </Text>
                              </Button>
                              <Button
                                data-active={pluginFilter.eq('wasm')}
                                class={SETTINGS_SEG}
                                onClick={setPluginFilter('wasm')}
                              >
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[11px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  WASM
                                </Text>
                              </Button>
                            </Row>
                          </Container>

                          <Container class={SETTINGS_CARD}>
                            <Column class="w-full gap-2.5">
                              <Column class="gap-0.5">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  Browser Sources
                                </Text>
                                <Text
                                  style={{ fontFamily: geist }}
                                  class={HINT}
                                >
                                  Choose which browsers appear in Bookmarks (bm)
                                  and Browser History (bh)
                                </Text>
                              </Column>
                              <Row class="w-full gap-2 flex-wrap">
                                {model.browser_sources.each(
                                  source => (
                                    <Container class="w-[226px] px-2.5 py-1.5 rounded-lg bg-white dark:bg-white/6 border border-[#151618]/8 dark:border-white/10">
                                      <Row class="w-full items-center">
                                        <Text
                                          style={{ fontFamily: geist }}
                                          class="text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                        >
                                          {source.name}
                                        </Text>
                                        <Spacer />
                                        {settingToggle(
                                          source.enabled,
                                          actions.toggleBrowserSource(
                                            source.id,
                                          ),
                                          'spark-browser-enabled',
                                          'spark-browser-disabled',
                                        )}
                                      </Row>
                                    </Container>
                                  ),
                                  { key: source => source.id },
                                )}
                              </Row>
                            </Column>
                          </Container>

                          <Container class="w-full rounded-xl overflow-hidden bg-white/82 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
                            <Column class="w-full px-3.5 pt-3 gap-0.5">
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                              >
                                Installed Plugins
                              </Text>
                            </Column>
                            {model.plugins
                              .filter(plugin =>
                                pluginFilter
                                  .eq('all')
                                  .or(
                                    pluginFilter
                                      .eq('core')
                                      .and(
                                        plugin.category.toLower().eq('core'),
                                      ),
                                  )
                                  .or(
                                    pluginFilter
                                      .eq('wasm')
                                      .and(
                                        plugin.category.toLower().eq('wasm'),
                                      ),
                                  )
                                  .or(
                                    pluginFilter
                                      .eq('builtin')
                                      .and(
                                        plugin.category
                                          .toLower()
                                          .eq('core')
                                          .not(),
                                      )
                                      .and(
                                        plugin.category
                                          .toLower()
                                          .eq('wasm')
                                          .not(),
                                      ),
                                  ),
                              )
                              .isEmpty()
                              .branch(
                                <Container class="w-full px-3.5 py-3">
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[12px] text-[#586065] dark:text-[#b4b7be]"
                                  >
                                    No plugins in this group
                                  </Text>
                                </Container>,
                                <Column class="w-full">
                                  {model.plugins
                                    .filter(plugin =>
                                      pluginFilter
                                        .eq('all')
                                        .or(
                                          pluginFilter
                                            .eq('core')
                                            .and(
                                              plugin.category
                                                .toLower()
                                                .eq('core'),
                                            ),
                                        )
                                        .or(
                                          pluginFilter
                                            .eq('wasm')
                                            .and(
                                              plugin.category
                                                .toLower()
                                                .eq('wasm'),
                                            ),
                                        )
                                        .or(
                                          pluginFilter
                                            .eq('builtin')
                                            .and(
                                              plugin.category
                                                .toLower()
                                                .eq('core')
                                                .not(),
                                            )
                                            .and(
                                              plugin.category
                                                .toLower()
                                                .eq('wasm')
                                                .not(),
                                            ),
                                        ),
                                    )
                                    .each(
                                      plugin => (
                                        <Container class="w-full px-3.5 py-2 border-t border-[#151618]/8 dark:border-white/8">
                                          <Row class="w-full gap-2 items-center">
                                            <Column class="gap-0.5">
                                              <Row class="gap-2 items-center">
                                                <Text
                                                  style={{ fontFamily: geist }}
                                                  class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                                >
                                                  {plugin.name}
                                                </Text>
                                                <Container class={KBD_CHIP}>
                                                  <Text
                                                    style={{
                                                      fontFamily: geistMono,
                                                    }}
                                                    class={KBD_TEXT}
                                                  >
                                                    {plugin.trigger}
                                                  </Text>
                                                </Container>
                                              </Row>
                                              <Text
                                                style={{ fontFamily: geist }}
                                                class={HINT}
                                              >
                                                {plugin.description}
                                              </Text>
                                              <Text
                                                style={{
                                                  fontFamily: geistMono,
                                                }}
                                                class="text-[10px] text-[#586065] dark:text-[#84878f]"
                                              >
                                                {plugin.category} ·{' '}
                                                {plugin.domains}
                                              </Text>
                                            </Column>
                                            <Spacer />
                                            {settingToggle(
                                              plugin.enabled,
                                              actions.togglePlugin(plugin.id),
                                              'spark-plugin-enabled',
                                              'spark-plugin-disabled',
                                            )}
                                          </Row>
                                        </Container>
                                      ),
                                      { key: plugin => plugin.id },
                                    )}
                                </Column>,
                              )}
                          </Container>
                        </Show>

                        <Show when={settingsTab.eq('snippets')}>
                          <Container class={SETTINGS_CARD}>
                            <Column class="w-full gap-2.5">
                              <Row class="w-full items-center">
                                {model.snippet_id.isEmpty().branch(
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                  >
                                    New Snippet
                                  </Text>,
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                  >
                                    Edit Snippet
                                  </Text>,
                                )}
                                <Spacer />
                                <Button
                                  class="px-1.5 py-0.5 rounded-md bg-transparent"
                                  onClick={batch(
                                    actions.clearSnippetDraft,
                                    focus('snippet-name'),
                                  )}
                                >
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                                  >
                                    Clear
                                  </Text>
                                </Button>
                              </Row>
                              <Row class="w-full gap-2.5">
                                <Column class="w-[222px] gap-1">
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                                  >
                                    Name
                                  </Text>
                                  <KitInput
                                    id="snippet-name"
                                    placeholder="Daily Standup"
                                    value={model.snippet_name}
                                    onChange={actions.setSnippetName}
                                    className={FIELD}
                                  />
                                </Column>
                                <Column class="w-[222px] gap-1">
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                                  >
                                    Keywords
                                  </Text>
                                  <KitInput
                                    id="snippet-keywords"
                                    placeholder="standup, daily"
                                    value={model.snippet_keywords}
                                    onChange={actions.setSnippetKeywords}
                                    className={FIELD}
                                  />
                                </Column>
                              </Row>
                              <Column class="w-full gap-1">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                                >
                                  Snippet Body
                                </Text>
                                <Container class="w-full h-[78px] px-2 py-1.5 rounded-[10px] bg-[#f1f4f7]/90 dark:bg-white/6 border border-[#151618]/10 dark:border-white/12 overflow-hidden">
                                  <TextEditor
                                    content={model.snippet_body}
                                    placeholder="Date: {date}"
                                    onAction={actions.setSnippetBody}
                                    class="text-[12px]"
                                  />
                                </Container>
                              </Column>
                              <Row class="w-full items-center">
                                <Row class="gap-1.5 items-center">
                                  <Button
                                    class="px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10"
                                    onClick={actions.appendSnippetToken(
                                      '{date}',
                                    )}
                                  >
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class="text-[10px] text-[#586065] dark:text-[#c7cad1]"
                                    >
                                      {'{date}'}
                                    </Text>
                                  </Button>
                                  <Button
                                    class="px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10"
                                    onClick={actions.appendSnippetToken(
                                      '{time}',
                                    )}
                                  >
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class="text-[10px] text-[#586065] dark:text-[#c7cad1]"
                                    >
                                      {'{time}'}
                                    </Text>
                                  </Button>
                                  <Button
                                    class="px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10"
                                    onClick={actions.appendSnippetToken(
                                      '{datetime}',
                                    )}
                                  >
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class="text-[10px] text-[#586065] dark:text-[#c7cad1]"
                                    >
                                      {'{datetime}'}
                                    </Text>
                                  </Button>
                                  <Button
                                    class="px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10"
                                    onClick={actions.appendSnippetToken(
                                      '{uuid}',
                                    )}
                                  >
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class="text-[10px] text-[#586065] dark:text-[#c7cad1]"
                                    >
                                      {'{uuid}'}
                                    </Text>
                                  </Button>
                                </Row>
                                <Spacer />
                                <KitButton
                                  variant="primary"
                                  size="sm"
                                  onClick={actions.saveSnippet}
                                >
                                  <Text
                                    style={{ fontFamily: geist }}
                                    class="text-[12px] font-medium text-white"
                                  >
                                    Save Snippet
                                  </Text>
                                </KitButton>
                              </Row>
                            </Column>
                          </Container>

                          <Container class="w-full rounded-xl overflow-hidden bg-white/82 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
                            {model.snippets.isEmpty().branch(
                              <Container class="w-full px-3.5 py-3">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[12px] text-[#586065] dark:text-[#b4b7be]"
                                >
                                  No snippets yet
                                </Text>
                              </Container>,
                              <Column class="w-full">
                                {model.snippets.each(
                                  snippet => (
                                    <Container class="w-full px-3.5 py-2 border-b border-[#151618]/8 dark:border-white/8">
                                      <Column class="w-full gap-0.5">
                                        <Row class="w-full gap-2 items-center">
                                          <Text
                                            style={{ fontFamily: geist }}
                                            class="text-[13px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                                          >
                                            {snippet.name}
                                          </Text>
                                          <Row class="gap-1 items-center">
                                            {snippet.keywords.each(
                                              keyword => (
                                                <Container class="px-1.5 py-0.5 rounded bg-[#e2e9ee] dark:bg-white/8">
                                                  <Text
                                                    style={{
                                                      fontFamily: geistMono,
                                                    }}
                                                    class="text-[10px] text-[#586065] dark:text-[#c7cad1]"
                                                  >
                                                    {keyword}
                                                  </Text>
                                                </Container>
                                              ),
                                              { key: keyword => keyword },
                                            )}
                                          </Row>
                                          <Spacer />
                                          <Button
                                            class="w-6 h-6 rounded-md bg-transparent"
                                            onClick={batch(
                                              actions.editSnippet(snippet.id),
                                              focus('snippet-name'),
                                            )}
                                          >
                                            <PencilSimpleIcon className="size-3.5 text-[#586065] dark:text-[#b4b7be]" />
                                          </Button>
                                          <Button
                                            class="w-6 h-6 rounded-md bg-transparent"
                                            onClick={actions.deleteSnippet(
                                              snippet.id,
                                            )}
                                          >
                                            <TrashIcon className="size-3.5 text-[#9f403d] dark:text-[#fe8983]" />
                                          </Button>
                                        </Row>
                                        <Text
                                          style={{ fontFamily: geistMono }}
                                          class="text-[11px] text-[#586065] dark:text-[#b4b7be]"
                                        >
                                          {snippet.body_preview}
                                        </Text>
                                      </Column>
                                    </Container>
                                  ),
                                  { key: snippet => snippet.id },
                                )}
                              </Column>,
                            )}
                          </Container>
                        </Show>
                      </Column>
                    </ScrollArea>
                  </Container>

                  <Container class="w-full h-[48px] px-5 border-t border-[#151618]/8 dark:border-white/8 bg-[#f1f4f7]/55 dark:bg-white/3">
                    <Row class="w-full h-full items-center">
                      {settingsTab.eq('snippets').branch(
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          Saved to snippets.json · Esc to close
                        </Text>,
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          Changes save automatically · Esc to close
                        </Text>,
                      )}
                      <Spacer />
                      <KitButton
                        variant="glass"
                        size="sm"
                        onClick={batch(
                          actions.handleEscape,
                          focus('spark-query'),
                        )}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium"
                        >
                          Done
                        </Text>
                      </KitButton>
                    </Row>
                  </Container>
                </Column>
              </Container>
            </Row>
          </GpuiGlass>
        </Motion>
      </Modal>

      {/* Dedicated First-Run Hotkey Onboarding Dialog (separate from Settings) */}
      <KitDialog
        open={model.show_onboarding}
        onClose={batch(actions.dismissOnboarding, focus('spark-query'))}
        title="Choose your launcher hotkey"
        description={model.hotkey_guidance
          .isEmpty()
          .select(
            'Replace macOS Spotlight (Cmd+Space) or keep Spotlight and bind another shortcut.',
            model.hotkey_guidance,
          )}
        footer={
          <Row class="w-full items-center">
            <KitButton
              data-testid="spark-onboarding-dismiss-btn"
              variant="ghost"
              size="sm"
              onClick={batch(actions.dismissOnboarding, focus('spark-query'))}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                Not now
              </Text>
            </KitButton>
            <Spacer />
            <KitButton
              variant="primary"
              size="sm"
              onClick={actions.disableSpotlightAndBindCmdSpace}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium text-white"
              >
                Replace Spotlight (Cmd+Space)
              </Text>
            </KitButton>
          </Row>
        }
      >
        <Column data-testid="spark-onboarding-dialog" class="w-full gap-3">
          {model.spotlight_conflict.branch(
            <Container class="w-full px-3 py-2 rounded-xl bg-[#ed8100]/12 border border-[#ed8100]/26">
              <Row class="w-full gap-2 items-center">
                <WarningCircleIcon className="size-4 text-[#c46a00] dark:text-[#f5a756]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] text-[#8a4b00] dark:text-[#f5a756]"
                >
                  Cmd+Space currently belongs to Spotlight or Input Sources.
                </Text>
              </Row>
            </Container>,
          )}
          <Column class="w-full gap-2">
            <Text
              style={{ fontFamily: geist }}
              class="text-[12px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
            >
              Or keep Spotlight and use a custom hotkey:
            </Text>
            <Row class="w-full gap-1.5 flex-wrap items-center">
              <KitButton
                variant="glass"
                size="sm"
                data-active={model.active_hotkey.eq('Alt+Space')}
                className={CHOICE_BTN}
                onClick={actions.chooseCustomHotkey('Alt+Space')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  Alt+Space
                </Text>
              </KitButton>
              <KitButton
                variant="glass"
                size="sm"
                data-active={model.active_hotkey.eq('Ctrl+Space')}
                className={CHOICE_BTN}
                onClick={actions.chooseCustomHotkey('Ctrl+Space')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  Ctrl+Space
                </Text>
              </KitButton>
              <KitButton
                variant="glass"
                size="sm"
                data-active={model.active_hotkey.eq('Cmd+Shift+Space')}
                className={CHOICE_BTN}
                onClick={actions.chooseCustomHotkey('Cmd+Shift+Space')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  Cmd+Shift+Space
                </Text>
              </KitButton>
              <KitButton
                variant="ghost"
                size="sm"
                onClick={actions.openKeyboardSettings}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  Keyboard Settings
                </Text>
              </KitButton>
            </Row>
          </Column>
        </Column>
      </KitDialog>
    </Stack>
  );
}
