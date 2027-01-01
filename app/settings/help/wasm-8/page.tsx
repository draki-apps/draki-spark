import SnippetsDoc from '../../../../ui/help/docs/snippets.mdx';
import SshConnectDoc from '../../../../ui/help/docs/ssh-connect.mdx';
import TailscaleDoc from '../../../../ui/help/docs/tailscale.mdx';
import TmuxDoc from '../../../../ui/help/docs/tmux.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'snippets', Component: SnippetsDoc },
  { id: 'ssh-connect', Component: SshConnectDoc },
  { id: 'tailscale', Component: TailscaleDoc },
  { id: 'tmux', Component: TmuxDoc },
] as const;

export default function WasmHelpGroup8() {
  return <HelpDocGroup docs={DOCS} />;
}
