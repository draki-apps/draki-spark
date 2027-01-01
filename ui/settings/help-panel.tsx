import {
  Button,
  Column,
  Container,
  Row,
  Show,
  Spacer,
  Text,
  useUiState,
} from '@draki/core';
import { KitButton } from '@draki/gpui-kit';
import {
  BookmarkSimpleIcon,
  BookOpenIcon,
  CaretRightIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { HELP_DOCS_META, type HelpDocMeta } from '../help/meta';
import { CARD, HINT, MUTED, SEG, SEG_TRACK, TITLE } from './styles';

type Tx = (english: string, chinese: string) => unknown;

const FEATURE_DOCS = HELP_DOCS_META.filter(d => d.category === 'feature');
const CORE_DOCS = HELP_DOCS_META.filter(d => d.category === 'core');
const WASM_DOCS = HELP_DOCS_META.filter(d => d.category === 'wasm');

function HelpDocRow({ doc, tx }: { doc: HelpDocMeta; tx: Tx }) {
  return (
    <Button
      data-testid={`spark-help-entry-${doc.id}`}
      class="w-full px-4 py-2.5 border-t border-[#151618]/8 dark:border-white/8 hover:bg-black/4 dark:hover:bg-white/6"
      onClick={actions.openHelp(doc.id)}
    >
      <Row class="w-full gap-3 items-center">
        <Column class="flex-1 min-w-0 gap-0.5">
          <Row class="w-full gap-2 items-center">
            <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
              {tx(doc.title, doc.titleZh)}
            </Text>
            <Container class="shrink-0 px-1.5 py-0.5 rounded bg-[#eef2f6] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10">
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-medium text-[#4a5259] dark:text-[#c0c5ce]"
              >
                {doc.trigger}
              </Text>
            </Container>
          </Row>
          <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
            {tx(doc.summary, doc.summaryZh)}
          </Text>
        </Column>
        <CaretRightIcon className={`size-3.5 shrink-0 ${MUTED}`} />
      </Row>
    </Button>
  );
}

function HelpSectionGroup({
  label,
  docs,
  tx,
}: {
  label: unknown;
  docs: readonly HelpDocMeta[];
  tx: Tx;
}) {
  return (
    <Column class="w-full gap-2">
      <Row class="w-full px-1 items-center gap-2">
        <Text
          style={{ fontFamily: geist }}
          class="text-[11px] font-semibold text-[#5a5c60] dark:text-[#97989b]"
        >
          {label}
        </Text>
        <Text
          style={{ fontFamily: geistMono }}
          class="text-[10px] text-[#586065] dark:text-[#868a91]"
        >
          {String(docs.length)}
        </Text>
      </Row>
      <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
        <Column class="w-full">
          {docs.map(doc => (
            <HelpDocRow key={doc.id} doc={doc} tx={tx} />
          ))}
        </Column>
      </Container>
    </Column>
  );
}

export function HelpPanel({ tx }: { tx: Tx }) {
  const [helpCategory, setHelpCategory] = useUiState('all', 'helpCategory');

  return (
    <Column data-testid="spark-help-viewer" class="w-full gap-4">
      <Show when={model.help_topic.eq('index')}>
        <Column data-testid="spark-help-directory" class="w-full gap-4">
          <Container class="w-full p-4 rounded-xl bg-[#f59e0b]/10 dark:bg-[#f59e0b]/12 border border-[#f59e0b]/28 dark:border-[#fbbf24]/25">
            <Row class="w-full gap-3 items-center">
              <Container class="w-8 h-8 shrink-0 rounded-lg bg-[#f59e0b]/20 dark:bg-[#fbbf24]/20 items-center content-center">
                <BookmarkSimpleIcon
                  weight="fill"
                  className="size-4 text-[#b45309] dark:text-[#fbbf24]"
                />
              </Container>
              <Column class="flex-1 min-w-0 gap-0.5">
                <Row class="w-full gap-2 items-center">
                  <Text
                    style={{ fontFamily: geist }}
                    class={`${TITLE} truncate`}
                  >
                    {tx('Global Single-Letter Marks', '全局单字母标记')}
                  </Text>
                  <Container class="shrink-0 px-1.5 py-0.5 rounded bg-[#f59e0b]/18 border border-[#f59e0b]/35">
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] font-bold text-[#9a5b00] dark:text-[#fde68a]"
                    >
                      mk / &apos;
                    </Text>
                  </Container>
                </Row>
                <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                  {tx(
                    "Pin folders, files, apps & URLs to 'a–'z for instant jumps",
                    "把文件夹、文件、应用和网址固定到 'a–'z，随时瞬时跳转",
                  )}
                </Text>
              </Column>
              <KitButton
                data-testid="spark-help-featured-marks-btn"
                variant="primary"
                size="sm"
                className="shrink-0"
                onClick={actions.openHelp('marks')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium text-white"
                >
                  {tx('Read Guide', '查看指南')}
                </Text>
              </KitButton>
            </Row>
          </Container>

          <Row class="w-full items-center">
            <Container class={SEG_TRACK}>
              <Row class="gap-1 items-center">
                <Button
                  data-active={helpCategory.eq('all')}
                  class={SEG}
                  onClick={setHelpCategory('all')}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium"
                  >
                    {tx('All', '全部')}
                  </Text>
                </Button>
                <Button
                  data-active={helpCategory.eq('feature')}
                  class={SEG}
                  onClick={setHelpCategory('feature')}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium"
                  >
                    {tx('Features', '内置功能')}
                  </Text>
                </Button>
                <Button
                  data-active={helpCategory.eq('core')}
                  class={SEG}
                  onClick={setHelpCategory('core')}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium"
                  >
                    {tx('Core', '核心')}
                  </Text>
                </Button>
                <Button
                  data-active={helpCategory.eq('wasm')}
                  class={SEG}
                  onClick={setHelpCategory('wasm')}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium"
                  >
                    WASM
                  </Text>
                </Button>
              </Row>
            </Container>
            <Spacer />
            <Text style={{ fontFamily: geistMono }} class={HINT}>
              {String(HELP_DOCS_META.length)} {tx('guides', '篇文档')}
            </Text>
          </Row>

          <Show when={helpCategory.eq('all').or(helpCategory.eq('feature'))}>
            <HelpSectionGroup
              label={tx('Built-in Features', '内置功能')}
              docs={FEATURE_DOCS}
              tx={tx}
            />
          </Show>
          <Show when={helpCategory.eq('all').or(helpCategory.eq('core'))}>
            <HelpSectionGroup
              label={tx('Core Capabilities', '核心能力')}
              docs={CORE_DOCS}
              tx={tx}
            />
          </Show>
          <Show when={helpCategory.eq('all').or(helpCategory.eq('wasm'))}>
            <HelpSectionGroup
              label={tx('WASM Plugins', 'WASM 插件')}
              docs={WASM_DOCS}
              tx={tx}
            />
          </Show>
        </Column>
      </Show>

      <Show
        when={model.help_found.not().and(model.help_topic.eq('index').not())}
      >
        <Container class={CARD}>
          <Column class="w-full gap-3">
            <Row class="w-full gap-2 items-center">
              <BookOpenIcon className={`size-4 ${MUTED}`} />
              <Text style={{ fontFamily: geist }} class={TITLE}>
                {tx(
                  'No bundled help guide for this plugin',
                  '该插件暂无内置帮助文档',
                )}
              </Text>
            </Row>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx(
                'Browse the built-in guides for all core features and bundled plugins.',
                '你可以浏览所有核心功能与内置插件的帮助指南。',
              )}
            </Text>
            <Row class="w-full items-center">
              <KitButton
                variant="primary"
                size="sm"
                onClick={actions.openHelp('index')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium text-white"
                >
                  {tx('Browse All Guides', '浏览全部文档')}
                </Text>
              </KitButton>
            </Row>
          </Column>
        </Container>
      </Show>
    </Column>
  );
}
