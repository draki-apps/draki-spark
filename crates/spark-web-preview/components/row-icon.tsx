import { Container } from '@draki/core';
import {
  BrowserIcon,
  CalculatorIcon,
  CertificateIcon,
  ClipboardTextIcon,
  CodeIcon,
  CubeIcon,
  FileCodeIcon,
  FileTextIcon,
  FileZipIcon,
  FolderIcon,
  GearSixIcon,
  GlobeIcon,
  HashIcon,
  HexagonIcon,
  LinkSimpleIcon,
  MonitorIcon,
  MoonIcon,
  PackageIcon,
  PaletteIcon,
  PlugsConnectedIcon,
  QrCodeIcon,
  ShieldCheckIcon,
  SlidersHorizontalIcon,
  SparkleIcon,
  TerminalWindowIcon,
  TextAaIcon,
} from '@phosphor-icons/react/ssr';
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
                                            <QrCodeIcon className="size-4 text-[#e2e8f0]" />,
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
          )}
      </Container>,
    );
}
