import { Button, Column, Container, Row, Spacer, Text } from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import { PencilSimpleIcon, TrashIcon } from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { chip, helpButton } from './bits';
import { CARD, FIELD, HINT, MUTED, TITLE } from './styles';

export function QuicklinksPanel() {
  const { t } = useSparkI18n();
  return (
    <Column class="w-full gap-3.5">
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Row class="w-full items-center">
            {model.quicklink_id.isEmpty().branch(
              <Text style={{ fontFamily: geist }} class={TITLE}>
                {t('settings.quicklinks.new')}
              </Text>,
              <Text style={{ fontFamily: geist }} class={TITLE}>
                {t('settings.quicklinks.edit')}
              </Text>,
            )}
            <Spacer />
            <Button
              class="px-2 py-0.5 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
              onClick={actions.clearQuicklinkDraft}
            >
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.quicklinks.clear')}
              </Text>
            </Button>
          </Row>
          <Row class="w-full gap-3">
            <Column class="flex-1 min-w-0 gap-1.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.quicklinks.name')}
              </Text>
              <KitInput
                id="quicklink-name"
                value={model.quicklink_name}
                onChange={actions.setQuicklinkName}
                className={FIELD}
              />
            </Column>
            <Column class="flex-1 min-w-0 gap-1.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.quicklinks.keyword')}
              </Text>
              <KitInput
                id="quicklink-keyword"
                value={model.quicklink_keyword}
                onChange={actions.setQuicklinkKeyword}
                className={FIELD}
              />
            </Column>
          </Row>
          <Column class="w-full gap-1.5">
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.quicklinks.urlTemplate')}
            </Text>
            <KitInput
              id="quicklink-url"
              placeholder={t('settings.quicklinks.urlPlaceholder')}
              value={model.quicklink_url}
              onChange={actions.setQuicklinkUrl}
              className={FIELD}
            />
          </Column>
          <Row class="w-full gap-2 items-center">
            <Row class="gap-1.5 items-center">
              {chip('{query}', actions.appendQuicklinkToken('{query}'))}
              {chip('{raw_query}', actions.appendQuicklinkToken('{raw_query}'))}
            </Row>
            <Spacer />
            <KitButton
              variant="primary"
              size="sm"
              className="shrink-0"
              onClick={actions.saveQuicklink}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium text-white"
              >
                {t('settings.quicklinks.save')}
              </Text>
            </KitButton>
          </Row>
        </Column>
      </Container>
      <Row class="w-full px-1 gap-2 items-center">
        <Text style={{ fontFamily: geist }} class={HINT}>
          {t('settings.quicklinks.savedTo')}
        </Text>
        <Spacer />
        {helpButton(
          'spark-quicklinks-help-btn',
          t('settings.nav.help'),
          actions.openHelp('quicklinks'),
        )}
        <KitButton
          variant="glass"
          size="sm"
          onClick={actions.openQuicklinksFile}
        >
          <Text style={{ fontFamily: geist }} class="text-[12px] font-medium">
            {t('settings.quicklinks.openJson')}
          </Text>
        </KitButton>
      </Row>
      {model.quicklinks.isEmpty().branch(
        <Text style={{ fontFamily: geist }} class={HINT}>
          {t('settings.quicklinks.empty')}
        </Text>,
        <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
          <Column class="w-full">
            {model.quicklinks.each(
              link => (
                <Container class="w-full px-4 py-3 border-t border-[#151618]/8 dark:border-white/8">
                  <Row class="w-full gap-3 items-center">
                    <Column class="flex-1 min-w-0 gap-1">
                      <Text
                        data-testid="spark-settings-quicklink-name"
                        style={{ fontFamily: geist }}
                        class={`${TITLE} truncate`}
                      >
                        {link.name}
                      </Text>
                      <Text
                        style={{ fontFamily: geistMono }}
                        class={`${HINT} truncate`}
                      >
                        {link.keyword}
                      </Text>
                      <Text
                        style={{ fontFamily: geistMono }}
                        class={`${HINT} truncate`}
                      >
                        {link.url_template}
                      </Text>
                    </Column>
                    <Button
                      class="w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
                      onClick={actions.editQuicklink(link.id)}
                    >
                      <PencilSimpleIcon className={`size-3.5 ${MUTED}`} />
                    </Button>
                    <Button
                      class="w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
                      onClick={actions.deleteQuicklink(link.id)}
                    >
                      <TrashIcon className="size-3.5 text-[#9f403d]" />
                    </Button>
                  </Row>
                </Container>
              ),
              { key: link => link.id },
            )}
          </Column>
        </Container>,
      )}
    </Column>
  );
}
