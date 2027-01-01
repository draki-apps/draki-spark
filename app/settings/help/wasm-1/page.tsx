import AiDoc from '../../../../ui/help/docs/ai.mdx';
import ArchiveCompressDoc from '../../../../ui/help/docs/archive-compress.mdx';
import BitwardenDoc from '../../../../ui/help/docs/bitwarden.mdx';
import BookmarksDoc from '../../../../ui/help/docs/bookmarks.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'ai', Component: AiDoc },
  { id: 'archive-compress', Component: ArchiveCompressDoc },
  { id: 'bitwarden', Component: BitwardenDoc },
  { id: 'bookmarks', Component: BookmarksDoc },
] as const;

export default function WasmHelpGroup1() {
  return <HelpDocGroup docs={DOCS} />;
}
