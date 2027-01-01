import {
  type BoolExpr,
  Button,
  Column,
  Container,
  Row,
  Spacer,
  Text,
} from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import { CheckCircleIcon, QuestionIcon } from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton, onOffToggle } from './bits';
import { CARD, FIELD, HINT, SEG, SEG_TRACK, TITLE } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function PluginsPanel({
  tx,
  pluginFilter,
  setPluginFilter,
  tokenDraft,
  setTokenDraft,
  pluginMatches,
}: {
  tx: Tx;
  pluginFilter: { eq: (value: string) => BoolExpr };
  setPluginFilter: (value: string) => unknown;
  tokenDraft: unknown;
  setTokenDraft: (value: string) => unknown;
  pluginMatches: (category: {
    toLower: () => { eq: (value: string) => BoolExpr };
  }) => BoolExpr;
}) {
  return (
    <Column class="w-full gap-3.5">
      <Row class="w-full items-center">
        <Container class={SEG_TRACK}>
          <Row class="gap-1 items-center">
            <Button
              data-active={pluginFilter.eq('all')}
              class={SEG}
              onClick={setPluginFilter('all')}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[11px] font-medium"
              >
                {tx('All', '全部')}
              </Text>
            </Button>
            <Button
              data-active={pluginFilter.eq('core')}
              class={SEG}
              onClick={setPluginFilter('core')}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[11px] font-medium"
              >
                {tx('Core', '核心')}
              </Text>
            </Button>
            <Button
              data-active={pluginFilter.eq('wasm')}
              class={SEG}
              onClick={setPluginFilter('wasm')}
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
        {helpButton(
          'spark-plugins-all-help-btn',
          tx('All Guides', '全部指南'),
          actions.openHelp('index'),
        )}
      </Row>
      <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
        {model.plugins
          .filter(plugin => pluginMatches(plugin.category))
          .isEmpty()
          .branch(
            <Container class="w-full px-4 py-3.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {tx('No plugins in this group', '这个分组里没有插件')}
              </Text>
            </Container>,
            <Column class="w-full">
              {model.plugins
                .filter(plugin => pluginMatches(plugin.category))
                .each(
                  plugin => (
                    <Container class="w-full px-4 py-3 border-t border-[#151618]/8 dark:border-white/8">
                      <Row class="w-full gap-3 items-center">
                        <Column class="flex-1 min-w-0 gap-1">
                          <Row class="w-full gap-2 items-center">
                            <Text
                              data-testid="spark-plugin-name"
                              style={{ fontFamily: geist }}
                              class={`${TITLE} truncate`}
                            >
                              {plugin.name}
                            </Text>
                            {plugin.trigger
                              .isEmpty()
                              .not()
                              .branch(
                                <Text
                                  style={{ fontFamily: geistMono }}
                                  class={`${HINT} shrink-0`}
                                >
                                  {plugin.trigger}
                                </Text>,
                              )}
                          </Row>
                          <Text
                            style={{ fontFamily: geist }}
                            class={`${HINT} truncate`}
                          >
                            {plugin.description}
                          </Text>
                          {plugin.domains
                            .isEmpty()
                            .not()
                            .branch(
                              <Text
                                style={{ fontFamily: geistMono }}
                                class={`${HINT} truncate`}
                              >
                                {plugin.domains}
                              </Text>,
                            )}
                          {plugin.permissions
                            .isEmpty()
                            .not()
                            .branch(
                              <Text
                                data-testid="spark-plugin-permissions"
                                style={{ fontFamily: geistMono }}
                                class={`${HINT} truncate`}
                              >
                                {plugin.permissions}
                              </Text>,
                            )}
                        </Column>
                        <Row class="shrink-0 gap-2 items-center">
                          <Button
                            data-testid="spark-plugin-help-btn"
                            class="w-7 h-7 shrink-0 rounded-full bg-[#eef2f6] hover:bg-[#dfe7ee] dark:bg-white/8 dark:hover:bg-white/14 border border-[#151618]/8 dark:border-white/10"
                            onClick={actions.openHelp(plugin.id)}
                          >
                            <QuestionIcon className="size-3.5 text-[#0059c5] dark:text-[#60a5fa]" />
                          </Button>
                          {onOffToggle(
                            plugin.enabled,
                            actions.togglePlugin(plugin.id),
                            'spark-plugin-enabled',
                            'spark-plugin-disabled',
                          )}
                        </Row>
                      </Row>
                    </Container>
                  ),
                  { key: plugin => plugin.id },
                )}
            </Column>,
          )}
      </Container>
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Column class="gap-1">
            <Text style={{ fontFamily: geist }} class={TITLE}>
              {tx('Browser Sources', '浏览器来源')}
            </Text>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx(
                'Choose which browsers appear in Bookmarks and History',
                '选择哪些浏览器出现在书签和历史记录中',
              )}
            </Text>
          </Column>
          <Column class="w-full gap-2">
            {model.browser_sources.each(
              source => (
                <Container class="w-full px-3 py-2 rounded-lg bg-[#f6f8fa] dark:bg-white/6 border border-[#151618]/6 dark:border-white/10">
                  <Row class="w-full gap-3 items-center">
                    <Text
                      style={{ fontFamily: geist }}
                      class="flex-1 min-w-0 truncate text-[12px] font-medium"
                    >
                      {source.name}
                    </Text>
                    {onOffToggle(
                      source.enabled,
                      actions.toggleBrowserSource(source.id),
                      'spark-browser-enabled',
                      'spark-browser-disabled',
                    )}
                  </Row>
                </Container>
              ),
              { key: source => source.id },
            )}
          </Column>
        </Column>
      </Container>
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Row class="w-full gap-2 items-center">
            <Text
              style={{ fontFamily: geist }}
              class={`${TITLE} flex-1 min-w-0 truncate`}
            >
              {tx('GitHub Token', 'GitHub 令牌')}
            </Text>
            {model.github_token_saved.branch(
              <Row class="shrink-0 gap-1.5 items-center">
                <CheckCircleIcon
                  weight="fill"
                  className="size-3.5 text-[#1e8241]"
                />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] text-[#1e8241]"
                >
                  {tx('Saved', '已保存')}
                </Text>
              </Row>,
            )}
          </Row>
          <Row class="w-full gap-2.5 items-center">
            <Container class="flex-1 min-w-0">
              <KitInput
                id="github-token"
                placeholder="ghp_…"
                value={tokenDraft}
                onChange={setTokenDraft}
                secure
                className={FIELD}
              />
            </Container>
            <KitButton
              variant="primary"
              size="sm"
              className="shrink-0"
              onClick={actions.saveGithubToken(tokenDraft)}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium text-white"
              >
                {tx('Save', '保存')}
              </Text>
            </KitButton>
          </Row>
        </Column>
      </Container>
    </Column>
  );
}
