import WindowManagerDoc from '../../../../ui/help/docs/window-manager.mdx';
import WindowSwitcherDoc from '../../../../ui/help/docs/window-switcher.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'window-manager', Component: WindowManagerDoc },
  { id: 'window-switcher', Component: WindowSwitcherDoc },
] as const;

export default function WasmHelpGroup10() {
  return <HelpDocGroup docs={DOCS} />;
}
