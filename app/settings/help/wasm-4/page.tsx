import GithubDoc from '../../../../ui/help/docs/github.mdx';
import HashToolsDoc from '../../../../ui/help/docs/hash-tools.mdx';
import ImageToolsDoc from '../../../../ui/help/docs/image-tools.mdx';
import JwtCertDoc from '../../../../ui/help/docs/jwt-cert.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'github', Component: GithubDoc },
  { id: 'hash-tools', Component: HashToolsDoc },
  { id: 'image-tools', Component: ImageToolsDoc },
  { id: 'jwt-cert', Component: JwtCertDoc },
] as const;

export default function WasmHelpGroup4() {
  return <HelpDocGroup docs={DOCS} />;
}
