import CalculatorDoc from '../../../../ui/help/docs/calculator.mdx';
import ClipboardDoc from '../../../../ui/help/docs/clipboard.mdx';
import FilesDoc from '../../../../ui/help/docs/files.mdx';
import WebSearchDoc from '../../../../ui/help/docs/web-search.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'web-search', Component: WebSearchDoc },
  { id: 'calculator', Component: CalculatorDoc },
  { id: 'clipboard', Component: ClipboardDoc },
  { id: 'files', Component: FilesDoc },
] as const;

export default function CoreHelpPage() {
  return <HelpDocGroup docs={DOCS} />;
}
