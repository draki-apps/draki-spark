import {
  Button,
  batch,
  Column,
  Container,
  type DrakiChild,
  focus,
  MouseArea,
  Opaque,
  Row,
  ScrollArea,
  Spacer,
  type StrExpr,
  snapToEnd,
  Text,
  Tooltip,
} from '@draki/core';
import { KitDivider, KitInput } from '@draki/gpui-kit';
import {
  ClockCounterClockwiseIcon,
  MagnifyingGlassIcon,
  TrashIcon,
} from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { footerHint, IS_MAC } from './rows';
import { HINT, KBD_CHIP, KBD_TEXT } from './styles';

const CTRL_R_LABEL = IS_MAC ? '⌃R' : 'Ctrl+R';

function historyToneDot(tone: StrExpr): DrakiChild {
  const dot = (name: string, color: string, rest: DrakiChild) =>
    tone
      .eq(name)
      .branch(<Container class={`w-1.5 h-1.5 rounded-full ${color}`} />, rest);
  return dot(
    'blue',
    'bg-[#3B82F6]',
    dot(
      'orange',
      'bg-[#F59E0B]',
      dot(
        'green',
        'bg-[#22C55E]',
        dot(
          'purple',
          'bg-[#8B5CF6]',
          dot(
            'red',
            'bg-[#EF4444]',
            dot(
              'cyan',
              'bg-[#06B6D4]',
              <Container class="w-1.5 h-1.5 rounded-full bg-[#6B7280]" />,
            ),
          ),
        ),
      ),
    ),
  );
}

export function HistoryOverlay() {
  const { t } = useSparkI18n();
  const closeAndRestore = batch(
    actions.historyAction('close'),
    focus('spark-query'),
    snapToEnd('spark-query'),
  );

  return model.show_history_overlay.branch(
    <MouseArea onClick={closeAndRestore}>
      <Container class="w-full h-full bg-[#0d0e10]/40 items-center content-center">
        <Opaque>
          <Container
            data-testid="spark-history-overlay"
            class="w-[560px] p-3.5 rounded-2xl bg-[#f8f9fb]/97 dark:bg-[#14161c]/97 border border-[#151618]/12 dark:border-white/14 shadow-2xl"
          >
            <Column class="w-full gap-2.5">
              <Row class="w-full gap-2 items-center">
                <ClockCounterClockwiseIcon className="size-4 shrink-0 text-[#005cd4] dark:text-[#66b1ff]" />
                <Text
                  data-testid="spark-history-title"
                  style={{ fontFamily: geist }}
                  class="text-[13.5px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {t('history.title')}
                </Text>
                <Spacer />
                <Container class={KBD_CHIP}>
                  <Text
                    style={{ fontFamily: geistMono }}
                    class={`${KBD_TEXT} whitespace-nowrap`}
                  >
                    {`${CTRL_R_LABEL} · Esc`}
                  </Text>
                </Container>
              </Row>

              <KitInput
                id="spark-history-query"
                data-testid="spark-history-query"
                style={{ fontFamily: geist }}
                placeholder={t('history.filterPlaceholder')}
                value={model.history_query}
                onChange={actions.setHistoryQuery}
                className="w-full text-[13px]"
              />

              {model.history_entries.isEmpty().branch(
                <Column
                  data-testid="spark-history-empty"
                  class="w-full px-4 py-8 gap-1.5 items-center"
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[13px] font-medium text-[#3f4248] dark:text-[#c7cad1]"
                  >
                    {model.history_query
                      .trim()
                      .isEmpty()
                      .select(t('history.empty'), t('history.noMatches'))}
                  </Text>
                  {model.history_query
                    .trim()
                    .isEmpty()
                    .branch(
                      <Text
                        style={{ fontFamily: geist }}
                        class={`${HINT} text-center`}
                      >
                        {t('history.emptyHint')}
                      </Text>,
                    )}
                </Column>,
                <Container class="w-full max-h-[304px] overflow-hidden">
                  <ScrollArea
                    id="spark-history-list"
                    data-testid="spark-history-list"
                    scrollToIndex={model.history_selected_index}
                    class="w-full gap-1"
                  >
                    {model.history_entries.each(
                      (entry, index) => (
                        <Container
                          data-testid="spark-history-row"
                          data-active={model.history_selected_index.eq(index)}
                          class="w-full px-2 py-1 rounded-xl border border-transparent data-[active]:bg-[#006cec]/12 data-[active]:border-[#006cec]/24 dark:data-[active]:bg-[#1e89fd]/18 dark:data-[active]:border-[#5ca9ff]/28"
                        >
                          <Row class="w-full gap-2 items-center">
                            <Button
                              data-testid="spark-history-row-select"
                              class="flex-1 min-w-0 px-1 py-0.5 rounded-lg bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/6"
                              onClick={batch(
                                actions.historyAction(
                                  index.wrapText('exec:', ''),
                                ),
                                focus('spark-query'),
                                snapToEnd('spark-query'),
                              )}
                            >
                              <Row class="w-full gap-2 items-center overflow-hidden">
                                {entry.trigger_badge.isEmpty().branch(
                                  <Container class="shrink-0 p-1 rounded-md bg-[#101213]/6 dark:bg-white/8">
                                    <MagnifyingGlassIcon className="size-3 text-[#5a5c60] dark:text-[#a1a5ae]" />
                                  </Container>,
                                  <Container
                                    data-testid="spark-history-trigger-badge"
                                    class="shrink-0 px-1.5 py-0.5 rounded-full bg-[#101213]/6 dark:bg-white/10 border border-[#151618]/10 dark:border-white/12"
                                  >
                                    <Row class="gap-1 items-center">
                                      {historyToneDot(entry.trigger_tone)}
                                      <Text
                                        style={{ fontFamily: geist }}
                                        class="text-[10.5px] font-medium whitespace-nowrap text-[#1d2025] dark:text-[#e6e8ee]"
                                      >
                                        {entry.trigger_badge}
                                      </Text>
                                    </Row>
                                  </Container>,
                                )}

                                <Row
                                  data-testid="spark-history-query-spans"
                                  class="flex-1 min-w-0 gap-0 items-center overflow-hidden"
                                >
                                  {entry.segments.each(
                                    seg =>
                                      seg.is_match.branch(
                                        <Container
                                          data-testid="spark-history-highlight"
                                          class="px-0.5 rounded-[3px] bg-[#006cec]/18 dark:bg-[#5ca9ff]/26"
                                        >
                                          <Text
                                            data-testid="spark-history-highlight-text"
                                            style={{ fontFamily: geistMono }}
                                            class="text-[12.5px] font-semibold whitespace-nowrap text-[#005cd4] dark:text-[#8ec4ff]"
                                          >
                                            {seg.text}
                                          </Text>
                                        </Container>,
                                        <Text
                                          style={{ fontFamily: geistMono }}
                                          class="text-[12.5px] whitespace-nowrap text-[#0d0e10] dark:text-[#f2f3f5]"
                                        >
                                          {seg.text}
                                        </Text>,
                                      ),
                                    { key: seg => seg.key },
                                  )}
                                </Row>

                                {entry.frequency_label
                                  .isEmpty()
                                  .not()
                                  .branch(
                                    <Container
                                      data-testid="spark-history-freq"
                                      class="shrink-0 px-1.5 py-0.5 rounded-md bg-[#006cec]/10 dark:bg-[#5ca9ff]/14"
                                    >
                                      <Text
                                        style={{ fontFamily: geistMono }}
                                        class="text-[10px] font-semibold whitespace-nowrap text-[#005cd4] dark:text-[#8ec4ff]"
                                      >
                                        {entry.frequency_label}
                                      </Text>
                                    </Container>,
                                  )}

                                <Text
                                  data-testid="spark-history-time"
                                  style={{ fontFamily: geist }}
                                  class="shrink-0 text-[11px] whitespace-nowrap text-[#6b707a] dark:text-[#9ca3af]"
                                >
                                  {entry.relative_time}
                                </Text>
                              </Row>
                            </Button>

                            <Tooltip content={t('history.deleteTooltip')}>
                              <Button
                                data-testid="spark-history-delete-btn"
                                class="w-6 h-6 shrink-0 rounded-md bg-transparent hover:bg-[#e12330]/12 dark:hover:bg-[#f14348]/18"
                                onClick={batch(
                                  actions.historyAction(
                                    entry.id.concat(':delete'),
                                  ),
                                  focus('spark-history-query'),
                                )}
                              >
                                <TrashIcon className="size-3.5 text-[#7a7f89] dark:text-[#9ca3af]" />
                              </Button>
                            </Tooltip>
                          </Row>
                        </Container>
                      ),
                      { key: entry => entry.id },
                    )}
                  </ScrollArea>
                </Container>,
              )}

              <KitDivider />
              <Row class="w-full pt-0.5 gap-3 flex-wrap items-center">
                {footerHint(t('history.footerRun'), '↵')}
                {footerHint(t('history.footerEdit'), 'Tab')}
                {footerHint(t('history.footerCycle'), `${CTRL_R_LABEL} / ↑↓`)}
                {footerHint(t('history.footerDelete'), '⌫')}
                <Spacer />
                {footerHint(t('history.footerRestore'), 'Esc')}
              </Row>
            </Column>
          </Container>
        </Opaque>
      </Container>
    </MouseArea>,
  );
}
