import type { HelpDocPageItem } from '../settings/help-doc-view';
import AiDoc from './docs/ai.mdx';
import ArchiveCompressDoc from './docs/archive-compress.mdx';
import BitwardenDoc from './docs/bitwarden.mdx';
import BookmarksDoc from './docs/bookmarks.mdx';
import BrowserHistoryDoc from './docs/browser-history.mdx';
import BrowserTabsDoc from './docs/browser-tabs.mdx';
import CalculatorDoc from './docs/calculator.mdx';
import CaseConverterDoc from './docs/case-converter.mdx';
import ClipboardDoc from './docs/clipboard.mdx';
import ColorPickerDoc from './docs/color-picker.mdx';
import DevtoolsDoc from './docs/devtools.mdx';
import DockerManagerDoc from './docs/docker-manager.mdx';
import EditorProjectsDoc from './docs/editor-projects.mdx';
import EmojiDoc from './docs/emoji.mdx';
import FilesDoc from './docs/files.mdx';
import GithubDoc from './docs/github.mdx';
import HashToolsDoc from './docs/hash-tools.mdx';
import HotkeysDoc from './docs/hotkeys.mdx';
import ImageToolsDoc from './docs/image-tools.mdx';
import JwtCertDoc from './docs/jwt-cert.mdx';
import K8sManagerDoc from './docs/k8s-manager.mdx';
import KillProcessDoc from './docs/kill-process.mdx';
import LiveGrepDoc from './docs/live-grep.mdx';
import MarksDoc from './docs/marks.mdx';
import MenuBarDoc from './docs/menu-bar.mdx';
import OcrQrDoc from './docs/ocr-qr.mdx';
import OsSystemDoc from './docs/os-system.mdx';
import PdfToolsDoc from './docs/pdf-tools.mdx';
import PermissionsDoc from './docs/permissions.mdx';
import PkgRegistryDoc from './docs/pkg-registry.mdx';
import PortKillerDoc from './docs/port-killer.mdx';
import ProcessManagerDoc from './docs/process-manager.mdx';
import QrCodeDoc from './docs/qr-code.mdx';
import QuickNotesDoc from './docs/quick-notes.mdx';
import QuicklinksDoc from './docs/quicklinks.mdx';
import SnippetsDoc from './docs/snippets.mdx';
import SshConnectDoc from './docs/ssh-connect.mdx';
import SyncDoc from './docs/sync.mdx';
import TailscaleDoc from './docs/tailscale.mdx';
import TmuxDoc from './docs/tmux.mdx';
import TotpVaultDoc from './docs/totp-vault.mdx';
import TranslateDoc from './docs/translate.mdx';
import WebClipperDoc from './docs/web-clipper.mdx';
import WebSearchDoc from './docs/web-search.mdx';
import WindowManagerDoc from './docs/window-manager.mdx';
import WindowSwitcherDoc from './docs/window-switcher.mdx';

export const ALL_HELP_DOCS: readonly HelpDocPageItem[] = [
  { id: 'marks', Component: MarksDoc },
  { id: 'hotkeys', Component: HotkeysDoc },
  { id: 'sync', Component: SyncDoc },
  { id: 'permissions', Component: PermissionsDoc },
  { id: 'web-search', Component: WebSearchDoc },
  { id: 'calculator', Component: CalculatorDoc },
  { id: 'clipboard', Component: ClipboardDoc },
  { id: 'files', Component: FilesDoc },
  { id: 'ai', Component: AiDoc },
  { id: 'archive-compress', Component: ArchiveCompressDoc },
  { id: 'bitwarden', Component: BitwardenDoc },
  { id: 'bookmarks', Component: BookmarksDoc },
  { id: 'browser-history', Component: BrowserHistoryDoc },
  { id: 'browser-tabs', Component: BrowserTabsDoc },
  { id: 'case-converter', Component: CaseConverterDoc },
  { id: 'color-picker', Component: ColorPickerDoc },
  { id: 'devtools', Component: DevtoolsDoc },
  { id: 'docker-manager', Component: DockerManagerDoc },
  { id: 'editor-projects', Component: EditorProjectsDoc },
  { id: 'emoji', Component: EmojiDoc },
  { id: 'github', Component: GithubDoc },
  { id: 'hash-tools', Component: HashToolsDoc },
  { id: 'image-tools', Component: ImageToolsDoc },
  { id: 'jwt-cert', Component: JwtCertDoc },
  { id: 'k8s-manager', Component: K8sManagerDoc },
  { id: 'kill-process', Component: KillProcessDoc },
  { id: 'live-grep', Component: LiveGrepDoc },
  { id: 'menu-bar', Component: MenuBarDoc },
  { id: 'ocr-qr', Component: OcrQrDoc },
  { id: 'os-system', Component: OsSystemDoc },
  { id: 'pdf-tools', Component: PdfToolsDoc },
  { id: 'pkg-registry', Component: PkgRegistryDoc },
  { id: 'port-killer', Component: PortKillerDoc },
  { id: 'process-manager', Component: ProcessManagerDoc },
  { id: 'qr-code', Component: QrCodeDoc },
  { id: 'quick-notes', Component: QuickNotesDoc },
  { id: 'quicklinks', Component: QuicklinksDoc },
  { id: 'snippets', Component: SnippetsDoc },
  { id: 'ssh-connect', Component: SshConnectDoc },
  { id: 'tailscale', Component: TailscaleDoc },
  { id: 'tmux', Component: TmuxDoc },
  { id: 'totp-vault', Component: TotpVaultDoc },
  { id: 'translate', Component: TranslateDoc },
  { id: 'web-clipper', Component: WebClipperDoc },
  { id: 'window-manager', Component: WindowManagerDoc },
  { id: 'window-switcher', Component: WindowSwitcherDoc },
];
