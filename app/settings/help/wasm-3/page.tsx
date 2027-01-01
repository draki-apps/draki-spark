import DevtoolsDoc from '../../../../ui/help/docs/devtools.mdx';
import DockerManagerDoc from '../../../../ui/help/docs/docker-manager.mdx';
import EditorProjectsDoc from '../../../../ui/help/docs/editor-projects.mdx';
import EmojiDoc from '../../../../ui/help/docs/emoji.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'devtools', Component: DevtoolsDoc },
  { id: 'docker-manager', Component: DockerManagerDoc },
  { id: 'editor-projects', Component: EditorProjectsDoc },
  { id: 'emoji', Component: EmojiDoc },
] as const;

export default function WasmHelpGroup3() {
  return <HelpDocGroup docs={DOCS} />;
}
