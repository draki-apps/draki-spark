import { Button, Column, Container, Row, Spacer, Text } from '@draki/core';
import { KitBadge, KitButton } from '@draki/gpui-kit';
import { BookmarkSimpleIcon, TrashIcon } from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton } from './bits';
import { CARD, HINT, TITLE } from './styles';

export function MarksPanel() {
  const { t } = useSparkI18n();
  return (
    <Column class="w-full gap-3.5">
      <Container class={CARD}>
        <Column class="w-full gap-2">
          <Row class="w-full gap-2 items-center">
            <BookmarkSimpleIcon className="size-4 text-[#b45309] dark:text-[#fbbf24]" />
            <Text
              style={{ fontFamily: geist }}
              class={`${TITLE} flex-1 min-w-0 truncate`}
            >
              {t('settings.marks.title')}
            </Text>
            {helpButton(
              'spark-marks-help-btn',
              t('settings.nav.help'),
              actions.openHelp('marks'),
            )}
          </Row>
          <Text style={{ fontFamily: geist }} class={HINT}>
            {t('settings.marks.hint')}
          </Text>
        </Column>
      </Container>
      <Row class="w-full px-1 items-center">
        <Text style={{ fontFamily: geist }} class={HINT}>
          {t('settings.marks.savedTo')}
        </Text>
        <Spacer />
        <KitButton variant="glass" size="sm" onClick={actions.openMarksFile}>
          <Text style={{ fontFamily: geist }} class="text-[12px] font-medium">
            {t('settings.marks.openJson')}
          </Text>
        </KitButton>
      </Row>
      {model.marks.isEmpty().branch(
        <Text
          data-testid="spark-marks-empty"
          style={{ fontFamily: geist }}
          class={HINT}
        >
          {t('settings.marks.empty')}
        </Text>,
        <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
          <Column class="w-full">
            {model.marks.each(
              mark => (
                <Container
                  data-testid="spark-settings-mark-row"
                  class="w-full px-4 py-3 border-t border-[#151618]/8 dark:border-white/8"
                >
                  <Row class="w-full gap-3 items-center">
                    <Container class="shrink-0 px-2 py-0.5 rounded-full bg-[#f59e0b]/14 border border-[#f59e0b]/35">
                      <Text
                        data-testid="spark-settings-mark-slot"
                        style={{ fontFamily: geistMono }}
                        class="text-[12px] font-bold text-[#9a5b00] dark:text-[#fde68a]"
                      >
                        &apos;{mark.slot}
                      </Text>
                    </Container>
                    <Column class="flex-1 min-w-0 gap-1">
                      <Row class="w-full gap-2 items-center">
                        <Text
                          style={{ fontFamily: geist }}
                          class={`${TITLE} truncate`}
                        >
                          {mark.label}
                        </Text>
                        <KitBadge
                          variant="glass"
                          className="shrink-0 px-1.5 py-0.5 text-[10px]"
                        >
                          {mark.kind}
                        </KitBadge>
                      </Row>
                      <Text
                        style={{ fontFamily: geistMono }}
                        class={`${HINT} truncate`}
                      >
                        {mark.target}
                      </Text>
                    </Column>
                    <Button
                      data-testid="spark-mark-delete-btn"
                      class="w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
                      onClick={actions.deleteMark(mark.slot)}
                    >
                      <TrashIcon className="size-3.5 text-[#9f403d]" />
                    </Button>
                  </Row>
                </Container>
              ),
              { key: mark => mark.slot },
            )}
          </Column>
        </Container>,
      )}
    </Column>
  );
}
