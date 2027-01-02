import {
  type BoolExpr,
  Button,
  Column,
  Container,
  makeBoolExpr,
  makeStrExpr,
  Row,
  Show,
  Spacer,
  type StrExpr,
  Text,
  useUiState,
} from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import {
  BookmarkSimpleIcon,
  BookOpenIcon,
  CaretRightIcon,
  MagnifyingGlassIcon,
  XIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { SPARK_CATALOG, useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { HELP_DOCS_META, type HelpDocMeta } from '../help/meta';
import { CARD, FIELD, HINT, MUTED, SEG, SEG_TRACK, TITLE } from './styles';

const FEATURE_DOCS = HELP_DOCS_META.filter(d => d.category === 'feature');
const CORE_DOCS = HELP_DOCS_META.filter(d => d.category === 'core');
const WASM_DOCS = HELP_DOCS_META.filter(d => d.category === 'wasm');

function docMatchesFilter(doc: HelpDocMeta, query: StrExpr): BoolExpr {
  const en = SPARK_CATALOG.messages.en as Readonly<Record<string, string>>;
  const zh = SPARK_CATALOG.messages['zh-CN'] as Readonly<
    Record<string, string>
  >;
  const haystack = [
    doc.id,
    doc.trigger,
    en[doc.titleKey] ?? '',
    zh[doc.titleKey] ?? '',
    en[doc.summaryKey] ?? '',
    zh[doc.summaryKey] ?? '',
  ].join('\n');
  return query
    .isEmpty()
    .or(
      makeStrExpr({ kind: 'literal_string', value: haystack }).containsCi(
        query,
      ),
    );
}

function anyDocMatches(docs: readonly HelpDocMeta[], query: StrExpr): BoolExpr {
  return docs.reduce<BoolExpr>(
    (acc, doc) => acc.or(docMatchesFilter(doc, query)),
    makeBoolExpr({ kind: 'literal_bool', value: false }),
  );
}

function HelpDocRow({ doc }: { doc: HelpDocMeta }) {
  const { t } = useSparkI18n();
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
              {t(doc.titleKey)}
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
            {t(doc.summaryKey)}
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
  query,
}: {
  label: unknown;
  docs: readonly HelpDocMeta[];
  query: StrExpr;
}) {
  return (
    <Show when={anyDocMatches(docs, query)}>
      <Column class="w-full gap-2">
        <Row class="w-full px-1 items-center gap-2">
          <Text
            style={{ fontFamily: geist }}
            class="text-[11px] font-semibold text-[#5a5c60] dark:text-[#97989b]"
          >
            {label}
          </Text>
          <Show when={query.isEmpty()}>
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#586065] dark:text-[#868a91]"
            >
              {String(docs.length)}
            </Text>
          </Show>
        </Row>
        <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
          <Column class="w-full">
            {docs.map(doc => (
              <Show key={doc.id} when={docMatchesFilter(doc, query)}>
                <HelpDocRow doc={doc} />
              </Show>
            ))}
          </Column>
        </Container>
      </Column>
    </Show>
  );
}

export function HelpPanel() {
  const { t } = useSparkI18n();
  const [helpCategory, setHelpCategory] = useUiState('all', 'helpCategory');
  const [helpFilter, setHelpFilter] = useUiState('', 'helpFilter');
  const query = helpFilter.trim();

  const showFeature = helpCategory.eq('all').or(helpCategory.eq('feature'));
  const showCore = helpCategory.eq('all').or(helpCategory.eq('core'));
  const showWasm = helpCategory.eq('all').or(helpCategory.eq('wasm'));
  const hasVisibleMatch = showFeature
    .and(anyDocMatches(FEATURE_DOCS, query))
    .or(showCore.and(anyDocMatches(CORE_DOCS, query)))
    .or(showWasm.and(anyDocMatches(WASM_DOCS, query)));

  return (
    <Column data-testid="spark-help-viewer" class="w-full gap-4">
      <Show when={model.help_topic.eq('index')}>
        <Column data-testid="spark-help-directory" class="w-full gap-4">
          <Row class="w-full gap-2 items-center">
            <Container class="flex-1 min-w-0">
              <KitInput
                id="spark-help-filter"
                data-testid="spark-help-filter-input"
                style={{ fontFamily: geist }}
                placeholder={t('help.filterPlaceholder')}
                value={helpFilter}
                onChange={setHelpFilter}
                className={FIELD}
              />
            </Container>
            <Show when={query.isEmpty().not()}>
              <Button
                data-testid="spark-help-filter-clear"
                class="w-7 h-7 shrink-0 rounded-lg bg-[#e6ecf0] hover:bg-[#dce4ea] dark:bg-white/8 dark:hover:bg-white/14"
                onClick={setHelpFilter('')}
              >
                <XIcon className={`size-3.5 ${MUTED}`} />
              </Button>
            </Show>
          </Row>

          <Show when={query.isEmpty()}>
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
                      {t('help.featuredMarksTitle')}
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
                  <Text
                    style={{ fontFamily: geist }}
                    class={`${HINT} truncate`}
                  >
                    {t('help.featuredMarksHint')}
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
                    {t('help.readGuide')}
                  </Text>
                </KitButton>
              </Row>
            </Container>
          </Show>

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
                    {t('help.filterAll')}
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
                    {t('help.filterFeatures')}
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
                    {t('help.filterCore')}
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
                    {t('help.filterWasm')}
                  </Text>
                </Button>
              </Row>
            </Container>
            <Spacer />
            <Text style={{ fontFamily: geistMono }} class={HINT}>
              {t('help.guidesCount', { count: HELP_DOCS_META.length })}
            </Text>
          </Row>

          <Show when={showFeature}>
            <HelpSectionGroup
              label={t('help.sectionFeatures')}
              docs={FEATURE_DOCS}
              query={query}
            />
          </Show>
          <Show when={showCore}>
            <HelpSectionGroup
              label={t('help.sectionCore')}
              docs={CORE_DOCS}
              query={query}
            />
          </Show>
          <Show when={showWasm}>
            <HelpSectionGroup
              label={t('help.sectionWasm')}
              docs={WASM_DOCS}
              query={query}
            />
          </Show>

          <Show when={hasVisibleMatch.not()}>
            <Container data-testid="spark-help-filter-empty" class={CARD}>
              <Row class="w-full gap-3 items-center">
                <MagnifyingGlassIcon className={`size-4 shrink-0 ${MUTED}`} />
                <Text
                  style={{ fontFamily: geist }}
                  class={`flex-1 min-w-0 truncate ${HINT}`}
                >
                  {t('help.filterEmpty')}
                </Text>
                <KitButton
                  variant="glass"
                  size="sm"
                  className="shrink-0"
                  onClick={setHelpFilter('')}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[12px] font-medium"
                  >
                    {t('help.clearFilter')}
                  </Text>
                </KitButton>
              </Row>
            </Container>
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
                {t('help.notFoundTitle')}
              </Text>
            </Row>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('help.notFoundHint')}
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
                  {t('help.browseAllGuides')}
                </Text>
              </KitButton>
            </Row>
          </Column>
        </Container>
      </Show>
    </Column>
  );
}
