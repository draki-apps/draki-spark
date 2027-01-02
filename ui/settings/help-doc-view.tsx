import {
  Column,
  Container,
  type DrakiElement,
  Row,
  Show,
  Spacer,
  Text,
  useSearchParams,
} from '@draki/core';
import { KitBadge } from '@draki/gpui-kit';
import { type MdxComponents, Prose } from '@draki/mdx';
import { geistMono } from '../../app/fonts.ts';
import { type SparkI18nKey, useSparkI18n } from '../../app/i18n.ts';
import { sparkHelpProseComponents } from '../help/mdx-components';
import { type HelpCategory, requireHelpMeta } from '../help/meta';
import { HINT } from './styles';

export type HelpDocComponent = (props?: {
  components?: MdxComponents;
}) => DrakiElement;

export interface HelpDocPageItem {
  id: string;
  Component: HelpDocComponent;
}

function categoryBadgeKey(category: HelpCategory): SparkI18nKey {
  if (category === 'feature') return 'help.badgeFeature';
  if (category === 'core') return 'help.badgeCore';
  return 'help.badgeWasm';
}

export function HelpDocArticle({
  id,
  Component,
}: HelpDocPageItem): DrakiElement {
  const { t } = useSparkI18n();
  const meta = requireHelpMeta(id);
  const proseComponents = sparkHelpProseComponents();

  return (
    <Column data-testid={`spark-help-doc-${meta.id}`} class="w-full gap-3.5">
      <Container class="w-full px-3.5 py-2.5 rounded-xl bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
        <Row class="w-full gap-2 items-center">
          <KitBadge
            variant="glass"
            className="shrink-0 px-2 py-0.5 text-[10px]"
          >
            {t(categoryBadgeKey(meta.category))}
          </KitBadge>
          <Container class="shrink-0 px-2 py-0.5 rounded-md bg-[#eef2f6] dark:bg-white/10 border border-[#151618]/8 dark:border-white/10">
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[11px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
            >
              {meta.trigger}
            </Text>
          </Container>
          <Spacer />
          <Text style={{ fontFamily: geistMono }} class={HINT}>
            {meta.id}
          </Text>
        </Row>
      </Container>
      <Container class="w-full p-5 rounded-xl bg-white/88 dark:bg-white/4 border border-[#151618]/8 dark:border-white/10">
        <Prose
          size="sm"
          color="slate"
          maxWidth=""
          components={proseComponents}
          content={Component}
        />
      </Container>
    </Column>
  );
}

export function HelpDocGroup({
  docs,
}: {
  docs: readonly HelpDocPageItem[];
}): DrakiElement {
  const searchParams = useSearchParams();

  return (
    <Column data-testid="spark-help-viewer" class="w-full gap-4">
      {docs.map(doc => (
        <Show key={doc.id} when={searchParams.has(doc.id)}>
          <HelpDocArticle id={doc.id} Component={doc.Component} />
        </Show>
      ))}
    </Column>
  );
}
