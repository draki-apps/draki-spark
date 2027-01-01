import BrowserHistoryDoc from '../../../../ui/help/docs/browser-history.mdx';
import BrowserTabsDoc from '../../../../ui/help/docs/browser-tabs.mdx';
import CaseConverterDoc from '../../../../ui/help/docs/case-converter.mdx';
import ColorPickerDoc from '../../../../ui/help/docs/color-picker.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'browser-history', Component: BrowserHistoryDoc },
  { id: 'browser-tabs', Component: BrowserTabsDoc },
  { id: 'case-converter', Component: CaseConverterDoc },
  { id: 'color-picker', Component: ColorPickerDoc },
] as const;

export default function WasmHelpGroup2() {
  return <HelpDocGroup docs={DOCS} />;
}
