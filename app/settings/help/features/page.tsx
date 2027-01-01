import HotkeysDoc from '../../../../ui/help/docs/hotkeys.mdx';
import PermissionsDoc from '../../../../ui/help/docs/permissions.mdx';
import SyncDoc from '../../../../ui/help/docs/sync.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'hotkeys', Component: HotkeysDoc },
  { id: 'sync', Component: SyncDoc },
  { id: 'permissions', Component: PermissionsDoc },
] as const;

export default function FeaturesHelpPage() {
  return <HelpDocGroup docs={DOCS} />;
}
