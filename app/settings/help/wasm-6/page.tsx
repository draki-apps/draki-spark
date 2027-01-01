import OcrQrDoc from '../../../../ui/help/docs/ocr-qr.mdx';
import OsSystemDoc from '../../../../ui/help/docs/os-system.mdx';
import PdfToolsDoc from '../../../../ui/help/docs/pdf-tools.mdx';
import PkgRegistryDoc from '../../../../ui/help/docs/pkg-registry.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'ocr-qr', Component: OcrQrDoc },
  { id: 'os-system', Component: OsSystemDoc },
  { id: 'pdf-tools', Component: PdfToolsDoc },
  { id: 'pkg-registry', Component: PkgRegistryDoc },
] as const;

export default function WasmHelpGroup6() {
  return <HelpDocGroup docs={DOCS} />;
}
