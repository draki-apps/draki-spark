import TotpVaultDoc from '../../../../ui/help/docs/totp-vault.mdx';
import TranslateDoc from '../../../../ui/help/docs/translate.mdx';
import WebClipperDoc from '../../../../ui/help/docs/web-clipper.mdx';
import { HelpDocGroup } from '../../../../ui/settings/help-doc-view';

const DOCS = [
  { id: 'totp-vault', Component: TotpVaultDoc },
  { id: 'translate', Component: TranslateDoc },
  { id: 'web-clipper', Component: WebClipperDoc },
] as const;

export default function WasmHelpGroup9() {
  return <HelpDocGroup docs={DOCS} />;
}
