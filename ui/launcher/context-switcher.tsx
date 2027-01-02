import { Button, Container, Row, Stack, Text, Tooltip } from '@draki/core';
import { ArrowsLeftRightIcon, StackIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { KBD_CHIP, KBD_TEXT } from './styles';

const ACTIVE_PILL_CLS =
  'w-full h-full shrink-0 px-2.5 py-0.5 rounded-full border border-[#006cec]/50 bg-white shadow-sm dark:border-[#5ca9ff]/60 dark:bg-[#1e293b]';

const BACK_DECK_CLS =
  'px-2.5 py-0.5 rounded-full border border-transparent bg-transparent data-[active]:border-[#151618]/16 data-[active]:bg-[#d8e0ec]/92 dark:data-[active]:border-white/16 dark:data-[active]:bg-[#253349]/80';

const MID_DECK_CLS =
  'w-full h-full rounded-full border border-[#151618]/20 bg-[#e9edf4]/96 dark:border-[#94a3b8]/28 dark:bg-[#182234]/95';

const SIBLING_PILL_CLS =
  'shrink-0 px-2.5 py-0.5 rounded-full border border-[#151618]/12 bg-white/55 hover:bg-white/85 dark:border-white/14 dark:bg-white/6 dark:hover:bg-white/12';

const PILL_CLS =
  'shrink-0 px-2.5 py-0.5 rounded-full border border-[#151618]/10 bg-white/60 data-[active]:bg-[#006cec]/16 data-[active]:border-[#006cec]/40 dark:bg-white/8 dark:border-white/12';

/**
 * Stacked/layered context tool switcher.
 * Uses an unconditional normal-flow sizer in child 0 of `<Stack>` so GPUI computes the exact
 * intrinsic pill width while rendering stepped peek-out sibling card layers behind the active pill.
 */
export function ModePills() {
  const { t } = useSparkI18n();
  const hasMultiple = model.mode_pills.len().gt(1);
  const hasThreePlus = model.mode_pills.len().gt(2);
  const pillText = (pill: {
    id: { eq: (v: string) => { select: (a: unknown, b: unknown) => unknown } };
    label: unknown;
  }) => pill.id.eq('files').select(t('triggers.filesLabel'), pill.label);

  return model.mode_pills
    .isEmpty()
    .not()
    .branch(
      hasMultiple.branch(
        <Row
          data-testid="spark-mode-pills"
          data-stacked="true"
          class="w-full px-4 pb-2 pt-0.5 gap-2 items-center overflow-hidden"
        >
          <Container class="shrink-0 pb-1">
            <StackIcon className="size-3.5 text-[#005cd4] dark:text-[#66b1ff]" />
          </Container>

          <Row class="shrink-0 gap-1.5 items-center">
            {model.mode_pills.each(
              pill =>
                pill.active.branch(
                  <Stack data-testid="spark-mode-stack" class="shrink-0">
                    <Container class="pt-1 pl-1.5">
                      <Container
                        data-active={hasThreePlus}
                        class={BACK_DECK_CLS}
                      >
                        <Row class="gap-1.5 items-center">
                          <Container class="w-1.5 h-1.5 rounded-full bg-transparent" />
                          <Text
                            style={{ fontFamily: geist }}
                            class="text-[12px] font-semibold whitespace-nowrap text-transparent"
                          >
                            {pillText(pill)}
                          </Text>
                        </Row>
                      </Container>
                    </Container>
                    <Container class="pt-0.5 pl-[3px] pr-[3px] pb-0.5 w-full h-full">
                      <Container class={MID_DECK_CLS} />
                    </Container>
                    <Container class="pb-1 pr-1.5 w-full h-full">
                      <Button
                        data-testid="spark-mode-pill"
                        data-active={pill.active}
                        class={ACTIVE_PILL_CLS}
                        onClick={actions.selectMode(pill.id)}
                      >
                        <Row class="gap-1.5 items-center">
                          <Container class="w-1.5 h-1.5 rounded-full bg-[#006cec] dark:bg-[#5ca9ff]" />
                          <Text
                            data-testid="spark-mode-pill-label"
                            style={{ fontFamily: geist }}
                            class="text-[12px] font-semibold whitespace-nowrap text-[#0d0e10] dark:text-[#f8fafc]"
                          >
                            {pillText(pill)}
                          </Text>
                        </Row>
                      </Button>
                    </Container>
                  </Stack>,
                  <Container class="shrink-0 pb-1">
                    <Button
                      data-testid="spark-mode-pill"
                      data-active={pill.active}
                      class={SIBLING_PILL_CLS}
                      onClick={actions.selectMode(pill.id)}
                    >
                      <Text
                        data-testid="spark-mode-pill-label"
                        style={{ fontFamily: geist }}
                        class="text-[12px] font-medium whitespace-nowrap text-[#4a4e57] dark:text-[#c0c5d0]"
                      >
                        {pillText(pill)}
                      </Text>
                    </Button>
                  </Container>,
                ),
              { key: pill => pill.id },
            )}
          </Row>

          <Container class="shrink-0 pb-1">
            <Tooltip content={t('shell.cycleContextTools')}>
              <Button
                data-testid="spark-mode-cycle-btn"
                class="shrink-0"
                onClick={actions.cycleMode(1)}
              >
                <Container class={KBD_CHIP}>
                  <Row class="gap-1 items-center">
                    <Text
                      style={{ fontFamily: geistMono }}
                      class={`${KBD_TEXT} whitespace-nowrap`}
                    >
                      Tab
                    </Text>
                    <ArrowsLeftRightIcon className="size-3 text-[#005cd4] dark:text-[#66b1ff]" />
                  </Row>
                </Container>
              </Button>
            </Tooltip>
          </Container>

          <Container class="shrink-0 pb-1">
            <Text
              data-testid="spark-mode-count"
              style={{ fontFamily: geistMono }}
              class="shrink-0 text-[10px] font-medium whitespace-nowrap text-[#5a5f68] dark:text-[#9ea4b2]"
            >
              {t('shell.toolsCount', { count: model.mode_pills.len() })}
            </Text>
          </Container>
        </Row>,
        <Row
          data-testid="spark-mode-pills"
          class="w-full px-4 pb-2 gap-1.5 items-center"
        >
          {model.mode_pills.each(
            pill => (
              <Button
                data-testid="spark-mode-pill"
                data-active={pill.active}
                class={PILL_CLS}
                onClick={actions.selectMode(pill.id)}
              >
                <Text
                  data-testid="spark-mode-pill-label"
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium whitespace-nowrap text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {pillText(pill)}
                </Text>
              </Button>
            ),
            { key: pill => pill.id },
          )}
        </Row>,
      ),
    );
}
