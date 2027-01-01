import {
  Button,
  Container,
  type EventHandler,
  Image,
  type NumExpr,
  Row,
  Stack,
  type StrExpr,
  Text,
  Tooltip,
} from '@draki/core';
import {
  ClipboardTextIcon,
  CodeIcon,
  CopyIcon,
  CubeIcon,
  FileZipIcon,
  FolderOpenIcon,
  HexagonIcon,
  ImageIcon,
  PackageIcon,
  PaletteIcon,
  PlugsConnectedIcon,
  QrCodeIcon,
  SpeakerHighIcon,
  TerminalWindowIcon,
  TextAaIcon,
  TrashIcon,
  WifiHighIcon,
} from '@phosphor-icons/react/ssr';
import { model } from '../../app/.draki/page.gen';
import { geistMono } from '../../app/fonts.ts';
import { fileTypeIcon, resultIcon } from './icons';
import { ICON_TILE, KBD_CHIP, KBD_TEXT, RESULT_SLOT } from './styles';

export function resultGlyph(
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
                    .eq('wifi')
                    .branch(
                      <WifiHighIcon
                        weight="duotone"
                        className="size-[22px] text-[#0A84FF] dark:text-[#64D2FF]"
                      />,
                      iconKey
                        .eq('sound')
                        .branch(
                          <SpeakerHighIcon
                            weight="duotone"
                            className="size-[22px] text-[#6366F1] dark:text-[#818CF8]"
                          />,
                          iconKey
                            .eq('finder')
                            .branch(
                              <FolderOpenIcon
                                weight="duotone"
                                className="size-[22px] text-[#0A84FF] dark:text-[#64D2FF]"
                              />,
                              iconKey
                                .eq('network')
                                .branch(
                                  <PlugsConnectedIcon
                                    weight="duotone"
                                    className="size-[22px] text-[#0EA5E9] dark:text-[#38BDF8]"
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
                                          fileTypeIcon(
                                            iconCategory,
                                            'size-[22px]',
                                          ),
                                          resultIcon(iconKey),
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

export function resultIconWithLeap(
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
    <Stack class="w-9 h-9 shrink-0">
      {resultGlyph(iconKey, iconPath, iconCategory, swatch)}
      {showBadge.branch(
        <Container
          data-testid="spark-leap-index"
          class="w-4 h-4 rounded-md bg-[#4f46e5] border border-[#f59e0b] items-center content-center"
        >
          <Text
            data-testid="spark-leap-index-text"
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

export function leapKeyLabel(letter: StrExpr) {
  return (
    <Text
      style={{ fontFamily: geistMono }}
      class="text-[10px] font-bold text-white"
    >
      {letter}
    </Text>
  );
}

export function leapLetterBadge(letter: StrExpr) {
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

export function secondaryGlyph(iconKey: StrExpr, iconPath: StrExpr) {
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
                              iconKey
                                .eq('trash')
                                .branch(
                                  <TrashIcon className="size-4 text-[#c81e2a] dark:text-[#ff7b7f]" />,
                                  <CopyIcon className="size-4 text-[#5a5c60] dark:text-[#c7cad1]" />,
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        ),
    );
}

const SECONDARY_SLOT_TEST_IDS = [
  'spark-secondary-1',
  'spark-secondary-2',
  'spark-secondary-3',
  'spark-secondary-4',
  'spark-secondary-5',
] as const;

export function secondaryChip(
  action: {
    slot_hint: StrExpr;
    icon_key: StrExpr;
    icon_path: StrExpr;
    tooltip: StrExpr;
    letter: StrExpr;
  },
  idx: NumExpr,
  onClick: EventHandler,
) {
  return (
    <Stack class="shrink-0">
      <Tooltip content={action.tooltip}>
        <Button
          class="shrink-0 px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
          onClick={onClick}
        >
          <Row class="gap-1 items-center">
            {model.vim_mode.and(model.vim_normal).branch(
              leapLetterBadge(action.letter),
              <Container class={KBD_CHIP}>
                <Text
                  data-testid="spark-kbd-chip-text"
                  style={{ fontFamily: geistMono }}
                  class={KBD_TEXT}
                >
                  {action.slot_hint}
                </Text>
              </Container>,
            )}
            {secondaryGlyph(action.icon_key, action.icon_path)}
          </Row>
        </Button>
      </Tooltip>
      {SECONDARY_SLOT_TEST_IDS.map((testId, slot) =>
        idx
          .eq(slot)
          .branch(<Container data-testid={testId} class="w-full h-full" />),
      )}
    </Stack>
  );
}
