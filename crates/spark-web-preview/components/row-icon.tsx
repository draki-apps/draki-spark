import { Container } from '@draki/core';
import { BrowserIcon } from '@phosphor-icons/react/dist/ssr/Browser';
import { CalculatorIcon } from '@phosphor-icons/react/dist/ssr/Calculator';
import { CertificateIcon } from '@phosphor-icons/react/dist/ssr/Certificate';
import { ClipboardTextIcon } from '@phosphor-icons/react/dist/ssr/ClipboardText';
import { CodeIcon } from '@phosphor-icons/react/dist/ssr/Code';
import { CubeIcon } from '@phosphor-icons/react/dist/ssr/Cube';
import { FileCodeIcon } from '@phosphor-icons/react/dist/ssr/FileCode';
import { FileTextIcon } from '@phosphor-icons/react/dist/ssr/FileText';
import { FileZipIcon } from '@phosphor-icons/react/dist/ssr/FileZip';
import { FolderIcon } from '@phosphor-icons/react/dist/ssr/Folder';
import { GearSixIcon } from '@phosphor-icons/react/dist/ssr/GearSix';
import { GithubLogoIcon } from '@phosphor-icons/react/dist/ssr/GithubLogo';
import { GlobeIcon } from '@phosphor-icons/react/dist/ssr/Globe';
import { HashIcon } from '@phosphor-icons/react/dist/ssr/Hash';
import { HexagonIcon } from '@phosphor-icons/react/dist/ssr/Hexagon';
import { LinkSimpleIcon } from '@phosphor-icons/react/dist/ssr/LinkSimple';
import { MonitorIcon } from '@phosphor-icons/react/dist/ssr/Monitor';
import { MoonIcon } from '@phosphor-icons/react/dist/ssr/Moon';
import { NotePencilIcon } from '@phosphor-icons/react/dist/ssr/NotePencil';
import { PackageIcon } from '@phosphor-icons/react/dist/ssr/Package';
import { PaletteIcon } from '@phosphor-icons/react/dist/ssr/Palette';
import { PlugsConnectedIcon } from '@phosphor-icons/react/dist/ssr/PlugsConnected';
import { QrCodeIcon } from '@phosphor-icons/react/dist/ssr/QrCode';
import { ShieldCheckIcon } from '@phosphor-icons/react/dist/ssr/ShieldCheck';
import { SlidersHorizontalIcon } from '@phosphor-icons/react/dist/ssr/SlidersHorizontal';
import { SparkleIcon } from '@phosphor-icons/react/dist/ssr/Sparkle';
import { TerminalWindowIcon } from '@phosphor-icons/react/dist/ssr/TerminalWindow';
import { TextAaIcon } from '@phosphor-icons/react/dist/ssr/TextAa';
import type { DisplayRowExpr } from '../app/.draki/page.gen';

import { ICON_TILE } from './classes';

export function RowIcon(row: DisplayRowExpr) {
  return row.swatch_hex
    .isEmpty()
    .not()
    .branch(
      <Container
        class="w-8 h-8 rounded-lg border border-black/15 dark:border-white/20"
        style={{ backgroundColor: row.swatch_hex }}
      />,
      <Container class={ICON_TILE}>
        {row.icon_key
          .eq('note')
          .branch(
            <NotePencilIcon className="size-4 text-[#f59e0b]" />,
            row.icon_key
              .eq('folder')
              .branch(
                <FolderIcon className="size-4 text-[#f59e0b]" />,
                row.icon_key
                  .eq('file-code')
                  .branch(
                    <FileCodeIcon className="size-4 text-[#38bdf8]" />,
                    row.icon_key
                      .eq('file-text')
                      .branch(
                        <FileTextIcon className="size-4 text-[#94a3b8]" />,
                        row.icon_key
                          .eq('archive')
                          .branch(
                            <FileZipIcon className="size-4 text-[#f97316]" />,
                            row.icon_key
                              .eq('calculator')
                              .branch(
                                <CalculatorIcon className="size-4 text-[#2b8cff]" />,
                                row.icon_key
                                  .eq('hash')
                                  .branch(
                                    <HashIcon className="size-4 text-[#a78bfa]" />,
                                    row.icon_key
                                      .eq('palette')
                                      .branch(
                                        <PaletteIcon className="size-4 text-[#ec4899]" />,
                                        row.icon_key
                                          .eq('text-aa')
                                          .branch(
                                            <TextAaIcon className="size-4 text-[#06b6d4]" />,
                                            row.icon_key
                                              .eq('qrcode')
                                              .branch(
                                                <QrCodeIcon className="size-4 text-[#374151] dark:text-[#e2e8f0]" />,
                                                row.icon_key
                                                  .eq('browser')
                                                  .branch(
                                                    <BrowserIcon className="size-4 text-[#38bdf8]" />,
                                                    row.icon_key
                                                      .eq('link')
                                                      .branch(
                                                        <LinkSimpleIcon className="size-4 text-[#34d399]" />,
                                                        row.icon_key
                                                          .eq('shield')
                                                          .branch(
                                                            <ShieldCheckIcon className="size-4 text-[#10b981]" />,
                                                            row.icon_key
                                                              .eq('certificate')
                                                              .branch(
                                                                <CertificateIcon className="size-4 text-[#fbbf24]" />,
                                                                row.icon_key
                                                                  .eq('docker')
                                                                  .branch(
                                                                    <CubeIcon className="size-4 text-[#0ea5e9]" />,
                                                                    row.icon_key
                                                                      .eq(
                                                                        'kubernetes',
                                                                      )
                                                                      .branch(
                                                                        <HexagonIcon className="size-4 text-[#3b82f6]" />,
                                                                        row.icon_key
                                                                          .eq(
                                                                            'network',
                                                                          )
                                                                          .branch(
                                                                            <PlugsConnectedIcon className="size-4 text-[#f43f5e]" />,
                                                                            row.icon_key
                                                                              .eq(
                                                                                'terminal',
                                                                              )
                                                                              .branch(
                                                                                <TerminalWindowIcon className="size-4 text-[#22c55e]" />,
                                                                                row.icon_key
                                                                                  .eq(
                                                                                    'clipboard',
                                                                                  )
                                                                                  .branch(
                                                                                    <ClipboardTextIcon className="size-4 text-[#22c55e]" />,
                                                                                    row.icon_key
                                                                                      .eq(
                                                                                        'package',
                                                                                      )
                                                                                      .branch(
                                                                                        <PackageIcon className="size-4 text-[#fb923c]" />,
                                                                                        row.icon_key
                                                                                          .eq(
                                                                                            'moon',
                                                                                          )
                                                                                          .branch(
                                                                                            <MoonIcon className="size-4 text-[#818cf8]" />,
                                                                                            row.icon_key
                                                                                              .eq(
                                                                                                'monitor',
                                                                                              )
                                                                                              .branch(
                                                                                                <MonitorIcon className="size-4 text-[#60a5fa]" />,
                                                                                                row.icon_key
                                                                                                  .eq(
                                                                                                    'sliders',
                                                                                                  )
                                                                                                  .branch(
                                                                                                    <SlidersHorizontalIcon className="size-4 text-[#2b8cff]" />,
                                                                                                    row.icon_key
                                                                                                      .eq(
                                                                                                        'code',
                                                                                                      )
                                                                                                      .branch(
                                                                                                        <CodeIcon className="size-4 text-[#38bdf8]" />,
                                                                                                        row.icon_key
                                                                                                          .eq(
                                                                                                            'gear',
                                                                                                          )
                                                                                                          .branch(
                                                                                                            <GearSixIcon className="size-4 text-[#94a3b8]" />,
                                                                                                            row.icon_key
                                                                                                              .eq(
                                                                                                                'github',
                                                                                                              )
                                                                                                              .branch(
                                                                                                                <GithubLogoIcon className="size-4 text-[#111318] dark:text-[#e2e8f0]" />,
                                                                                                                row.icon_key
                                                                                                                  .eq(
                                                                                                                    'globe',
                                                                                                                  )
                                                                                                                  .branch(
                                                                                                                    <GlobeIcon className="size-4 text-[#60a5fa]" />,
                                                                                                                    <SparkleIcon className="size-4 text-[#2b8cff]" />,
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
          )}
      </Container>,
    );
}
