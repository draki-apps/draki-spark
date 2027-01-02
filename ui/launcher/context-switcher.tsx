import { Button, Container, Row, Text, Tooltip } from '@draki/core';
import { ArrowsLeftRightIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { KBD_CHIP, KBD_TEXT } from './styles';

const ACTIVE_PILL_CLS =
  'shrink-0 px-2.5 py-0.5 rounded-full border border-[#006cec]/45 bg-white shadow-xs dark:border-[#5ca9ff]/55 dark:bg-[#1e293b]';

const SIBLING_PILL_CLS =
  'shrink-0 px-2.5 py-0.5 rounded-full border border-[#151618]/10 bg-white/55 hover:bg-white/85 dark:border-white/12 dark:bg-white/6 dark:hover:bg-white/12';

const PILL_CLS =
  'shrink-0 px-2.5 py-0.5 rounded-full border border-[#151618]/10 bg-white/60 data-[active]:bg-[#006cec]/16 data-[active]:border-[#006cec]/40 dark:bg-white/8 dark:border-white/12';

const CYCLE_CHIP_CLS = `${KBD_CHIP} hover:bg-[#101213]/10 dark:hover:bg-white/16`;

export function ModePills() {
  const { t } = useSparkI18n();
  const hasMultiple = model.mode_pills.len().gt(1);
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
          class="w-full px-4 pb-2.5 pt-1 gap-2 items-center overflow-hidden"
        >
          <Row class="shrink-0 gap-1.5 items-center">
            {model.mode_pills.each(
              pill =>
                pill.active.branch(
                  // Preserve `spark-mode-stack` around the active pill for BDD active-tool bounds lookup.
                  <Container data-testid="spark-mode-stack" class="shrink-0">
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
                  </Container>,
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
                  </Button>,
                ),
              { key: pill => pill.id },
            )}
          </Row>

          <Container class="shrink-0">
            <Tooltip content={t('shell.cycleContextTools')}>
              <Button
                data-testid="spark-mode-cycle-btn"
                class={CYCLE_CHIP_CLS}
                onClick={actions.cycleMode(1)}
              >
                <Row class="gap-1 items-center">
                  <Text
                    style={{ fontFamily: geistMono }}
                    class={`${KBD_TEXT} whitespace-nowrap`}
                  >
                    Tab
                  </Text>
                  <ArrowsLeftRightIcon className="size-3 text-[#005cd4] dark:text-[#66b1ff]" />
                </Row>
              </Button>
            </Tooltip>
          </Container>

          <Text
            data-testid="spark-mode-count"
            style={{ fontFamily: geistMono }}
            class="shrink-0 text-[10px] font-medium whitespace-nowrap text-[#5a5f68] dark:text-[#9ea4b2]"
          >
            {t('shell.toolsCount', { count: model.mode_pills.len() })}
          </Text>
        </Row>,
        <Row
          data-testid="spark-mode-pills"
          class="w-full px-4 pb-2.5 pt-1 gap-1.5 items-center"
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
