import {
  Button,
  batch,
  Column,
  Container,
  focus,
  Row,
  Spacer,
  Text,
  TextEditor,
} from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import {
  ArrowSquareOutIcon,
  PencilSimpleIcon,
  TrashIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { chip, helpButton } from './bits';
import { CARD, FIELD, HINT, MUTED, SNIPPET_PLACEHOLDER, TITLE } from './styles';

export function SnippetsPanel() {
  const { t } = useSparkI18n();
  return (
    <Column class="w-full gap-3.5">
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Row class="w-full items-center">
            {model.snippet_id.isEmpty().branch(
              <Text style={{ fontFamily: geist }} class={TITLE}>
                {t('settings.snippets.new')}
              </Text>,
              <Text style={{ fontFamily: geist }} class={TITLE}>
                {t('settings.snippets.edit')}
              </Text>,
            )}
            <Spacer />
            <Button
              class="px-2 py-0.5 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
              onClick={batch(actions.clearSnippetDraft, focus('snippet-name'))}
            >
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.snippets.clear')}
              </Text>
            </Button>
          </Row>
          <Row class="w-full gap-3">
            <Column class="flex-1 min-w-0 gap-1.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.snippets.name')}
              </Text>
              <KitInput
                id="snippet-name"
                placeholder={t('settings.snippets.namePlaceholder')}
                value={model.snippet_name}
                onChange={actions.setSnippetName}
                className={FIELD}
              />
            </Column>
            <Column class="flex-1 min-w-0 gap-1.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.snippets.keywords')}
              </Text>
              <KitInput
                id="snippet-keywords"
                placeholder={t('settings.snippets.keywordsPlaceholder')}
                value={model.snippet_keywords}
                onChange={actions.setSnippetKeywords}
                className={FIELD}
              />
            </Column>
          </Row>
          <Column class="w-full gap-1.5">
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.snippets.body')}
            </Text>
            <Container class="w-full h-[88px] px-2.5 py-2 rounded-[10px] bg-[#f1f4f7]/90 dark:bg-white/6 border border-[#151618]/10 dark:border-white/12 overflow-hidden">
              <TextEditor
                content={model.snippet_body}
                placeholder={t('settings.snippets.bodyPlaceholder')}
                onAction={actions.setSnippetBody}
                class="text-[12px]"
              />
            </Container>
          </Column>
          <Row class="w-full gap-2 items-center">
            <Row class="gap-1.5 items-center">
              {chip('{date}', actions.appendSnippetToken('{date}'))}
              {chip('{time}', actions.appendSnippetToken('{time}'))}
              {chip('{clipboard}', actions.appendSnippetToken('{clipboard}'))}
              {chip(
                SNIPPET_PLACEHOLDER,
                actions.appendSnippetToken(SNIPPET_PLACEHOLDER),
              )}
            </Row>
            <Spacer />
            <KitButton
              variant="primary"
              size="sm"
              className="shrink-0"
              onClick={actions.saveSnippet}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium text-white"
              >
                {t('settings.snippets.save')}
              </Text>
            </KitButton>
          </Row>
        </Column>
      </Container>
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Text style={{ fontFamily: geist }} class={TITLE}>
            {t('settings.snippets.importTitle')}
          </Text>
          {model.snippet_sources.isEmpty().branch(
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.snippets.noDirectories')}
            </Text>,
            <Column class="w-full gap-2">
              {model.snippet_sources.each(
                source => (
                  <Container class="w-full px-3 py-2 rounded-lg bg-[#f6f8fa] dark:bg-white/5 border border-[#151618]/6 dark:border-white/8">
                    <Row class="w-full gap-2.5 items-center">
                      <Column class="flex-1 min-w-0 gap-0.5">
                        <Text
                          style={{ fontFamily: geist }}
                          class="truncate text-[12px] font-medium"
                        >
                          {source.label}
                        </Text>
                        <Text style={{ fontFamily: geistMono }} class={HINT}>
                          {source.file_count}
                        </Text>
                      </Column>
                      <KitButton
                        variant="primary"
                        size="sm"
                        className="shrink-0"
                        onClick={actions.importSnippetSource(source.path)}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium text-white"
                        >
                          {t('settings.snippets.importAction')}
                        </Text>
                      </KitButton>
                      <KitButton
                        variant="glass"
                        size="sm"
                        className="shrink-0"
                        onClick={actions.openSnippetSource(source.path)}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium"
                        >
                          {t('settings.snippets.openJson')}
                        </Text>
                      </KitButton>
                    </Row>
                  </Container>
                ),
                { key: source => source.id },
              )}
            </Column>,
          )}
        </Column>
      </Container>
      <Row class="w-full px-1 gap-2 items-center">
        <Text style={{ fontFamily: geist }} class={HINT}>
          {t('settings.snippets.savedTo')}
        </Text>
        <Spacer />
        {helpButton(
          'spark-snippets-help-btn',
          t('settings.nav.help'),
          actions.openHelp('snippets'),
        )}
        <KitButton variant="glass" size="sm" onClick={actions.openSnippetsFile}>
          <Row class="gap-1.5 items-center">
            <Text style={{ fontFamily: geist }} class="text-[12px] font-medium">
              {t('settings.snippets.openJson')}
            </Text>
            <ArrowSquareOutIcon className={`size-3.5 ${MUTED}`} />
          </Row>
        </KitButton>
      </Row>
      {model.snippets.isEmpty().branch(
        <Text style={{ fontFamily: geist }} class={HINT}>
          {t('settings.snippets.empty')}
        </Text>,
        <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
          <Column class="w-full">
            {model.snippets.each(
              snippet => (
                <Container class="w-full px-4 py-3 border-t border-[#151618]/8 dark:border-white/8">
                  <Row class="w-full gap-3 items-center">
                    <Column class="flex-1 min-w-0 gap-1">
                      <Text
                        data-testid="spark-settings-snippet-name"
                        style={{ fontFamily: geist }}
                        class={`${TITLE} truncate`}
                      >
                        {snippet.name}
                      </Text>
                      <Row class="gap-1.5 items-center overflow-hidden">
                        {snippet.keywords.each(
                          keyword => (
                            <Text
                              style={{ fontFamily: geistMono }}
                              class={`${HINT} shrink-0`}
                            >
                              {keyword}
                            </Text>
                          ),
                          { key: keyword => keyword },
                        )}
                      </Row>
                      <Text
                        style={{ fontFamily: geistMono }}
                        class={`${HINT} truncate`}
                      >
                        {snippet.body_preview}
                      </Text>
                    </Column>
                    <Button
                      class="w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
                      onClick={batch(
                        actions.editSnippet(snippet.id),
                        focus('snippet-name'),
                      )}
                    >
                      <PencilSimpleIcon className={`size-3.5 ${MUTED}`} />
                    </Button>
                    <Button
                      class="w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
                      onClick={actions.deleteSnippet(snippet.id)}
                    >
                      <TrashIcon className="size-3.5 text-[#9f403d]" />
                    </Button>
                  </Row>
                </Container>
              ),
              { key: snippet => snippet.id },
            )}
          </Column>
        </Container>,
      )}
    </Column>
  );
}
