import K8sManagerDoc from '../../../../ui/help/docs/k8s-manager.mdx';
import KillProcessDoc from '../../../../ui/help/docs/kill-process.mdx';
import LiveGrepDoc from '../../../../ui/help/docs/live-grep.mdx';
import MenuBarDoc from '../../../../ui/help/docs/menu-bar.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'k8s-manager', Component: K8sManagerDoc },
  { id: 'kill-process', Component: KillProcessDoc },
  { id: 'live-grep', Component: LiveGrepDoc },
  { id: 'menu-bar', Component: MenuBarDoc },
] as const;

export default function WasmHelpGroup5() {
  return <HelpDocGroup docs={DOCS} />;
}
