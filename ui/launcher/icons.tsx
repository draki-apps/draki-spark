import type { StrExpr } from '@draki/core';
import {
  AppStoreLogoIcon,
  AppWindowIcon,
  ArrowClockwiseIcon,
  BookmarkSimpleIcon,
  CalculatorIcon,
  ClipboardTextIcon,
  CodeIcon,
  CommandIcon,
  CpuIcon,
  FileAudioIcon,
  FileCodeIcon,
  FileDocIcon,
  FileIcon,
  FileImageIcon,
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
  LockIcon,
  MagnifyingGlassIcon,
  MonitorIcon,
  MoonIcon,
  PlugIcon,
  PowerIcon,
  ShieldCheckIcon,
  SparkleIcon,
  TextAaIcon,
  TrashIcon,
} from '@phosphor-icons/react/ssr';
import Duckduckgo from '@thesvg/react/duckduckgo';
import Github from '@thesvg/react/github';
import Wikipedia from '@thesvg/react/wikipedia';
import Youtube from '@thesvg/react/youtube';
import { SiGoogle } from 'react-icons/si';
import {
  FILE_ARCHIVE,
  FILE_AUDIO,
  FILE_CODE,
  FILE_DOC,
  FILE_FOLDER,
  FILE_IMAGE,
  FILE_PDF,
  FILE_SHEET,
  FILE_SLIDE,
  FILE_VIDEO,
  INK_ICON,
  MUTED_ICON,
} from './styles';

// GPUI 0.3 Svg::paint rasterizes an alpha mask and tints it with style.text.color.
// Every icon needs an explicit text color. Duotone uses opacity 0.2 in that mask.
// Brand marks use @thesvg mono silhouettes; full-color variants collapse to one blob.
export function fileTypeIcon(category: StrExpr, sizeClass: string) {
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

export function resultIcon(key: StrExpr) {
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
