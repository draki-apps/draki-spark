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
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton, onOffToggle } from './bits';
import { CARD, FIELD, HINT, SEG, SEG_TRACK, TITLE } from './styles';

export function PluginsPanel({
  pluginFilter,
  setPluginFilter,
  pluginMatches,
}: {
  pluginFilter: { eq: (value: string) => BoolExpr };
  setPluginFilter: (value: string) => unknown;
  tokenDraft?: unknown;
  setTokenDraft?: (value: string) => unknown;
  pluginMatches: (category: {
    toLower: () => { eq: (value: string) => BoolExpr };
  }) => BoolExpr;
}) {
  const { t } = useSparkI18n();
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
                {t('settings.plugins.all')}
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
                {t('settings.plugins.core')}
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
                {t('settings.plugins.wasm')}
              </Text>
            </Button>
          </Row>
        </Container>
        <Spacer />
        {helpButton(
          'spark-plugins-all-help-btn',
          t('settings.plugins.allGuides'),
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
                {t('settings.plugins.emptyGroup')}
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
              {t('settings.plugins.browserSources')}
            </Text>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.plugins.browserHint')}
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
              {t('settings.plugins.githubToken')}
            </Text>
            {model.github_token_saved.branch(
              <Row class="shrink-0 gap-1.5 items-center">
                <CheckCircleIcon
                  weight="fill"
                  className="size-3.5 text-[#1e8241]"
                />
                <Text
                  data-testid="spark-github-token-saved"
                  style={{ fontFamily: geist }}
                  class="text-[11px] text-[#1e8241]"
                >
                  {t('settings.plugins.savedInKeychain')}
                </Text>
              </Row>,
            )}
          </Row>
          <Text style={{ fontFamily: geist }} class={HINT}>
            {t('settings.plugins.githubTokenHint')}
          </Text>
          <Row class="w-full gap-2.5 items-center">
            <Container class="flex-1 min-w-0">
              <KitInput
                id="github-token"
                placeholder="ghp_…"
                value={model.github_token_draft}
                onChange={actions.setGithubTokenDraft}
                secure
                className={FIELD}
              />
            </Container>
            <KitButton
              variant="primary"
              size="sm"
              className="shrink-0"
              onClick={actions.saveGithubToken(model.github_token_draft)}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium text-white"
              >
                {t('settings.plugins.save')}
              </Text>
            </KitButton>
            <KitButton
              variant="glass"
              size="sm"
              className="shrink-0"
              onClick={actions.clearGithubToken}
            >
              <Text
                data-testid="spark-github-clear-token"
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                {t('settings.plugins.clearToken')}
              </Text>
            </KitButton>
          </Row>
        </Column>
      </Container>
    </Column>
  );
}
