import PortKillerDoc from '../../../../ui/help/docs/port-killer.mdx';
import ProcessManagerDoc from '../../../../ui/help/docs/process-manager.mdx';
import QrCodeDoc from '../../../../ui/help/docs/qr-code.mdx';
import QuicklinksDoc from '../../../../ui/help/docs/quicklinks.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'port-killer', Component: PortKillerDoc },
  { id: 'process-manager', Component: ProcessManagerDoc },
  { id: 'qr-code', Component: QrCodeDoc },
  { id: 'quicklinks', Component: QuicklinksDoc },
] as const;

export default function WasmHelpGroup7() {
  return <HelpDocGroup docs={DOCS} />;
}
