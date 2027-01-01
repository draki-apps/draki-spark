import type { BoolExpr } from '@draki/core';
import {
  AppWindowIcon,
  BrowserIcon,
  CertificateIcon,
  CommandIcon,
  CpuIcon,
  CubeIcon,
  FilePdfIcon,
  FileZipIcon,
  GlobeIcon,
  HexagonIcon,
  ImageIcon,
  KeyIcon,
  MonitorIcon,
  PackageIcon,
  PlugIcon,
  PlugsConnectedIcon,
  QrCodeIcon,
  ScanIcon,
  ShieldCheckIcon,
  SparkleIcon,
  StackIcon,
  TerminalWindowIcon,
} from '@phosphor-icons/react/ssr';
import { model } from '../../app/.draki/page.gen';
import { logoPill, springPill } from './pills';
import {
  ARCHIVE_PILL,
  BUFFER_PILL,
  CLIPPER_PILL,
  CRATES_PILL,
  DOCKER_PILL,
  HASH_PILL,
  IMAGE_PILL,
  JWT_PILL,
  K8S_PILL,
  MENU_PILL,
  NPM_PILL,
  OCR_PILL,
  OTP_PILL,
  PDF_PILL,
  PLUG_PILL,
  PORT_PILL,
  QR_PILL,
  SSH_PILL,
  TABS_PILL,
  TOP_PILL,
  WINDOW_PILL,
  WINDOWS_PILL,
} from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function TriggerPillsMore({
  tx: _tx,
  pluginLabel,
  knownTrigger,
}: {
  tx: Tx;
  pluginLabel: unknown;
  knownTrigger: BoolExpr;
}) {
  return (
    <>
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
    </>
  );
}
