import { Button, Container, Row, Stack, Text, Tooltip } from '@draki/core';
import { ArrowsLeftRightIcon, StackIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { KBD_CHIP, KBD_TEXT } from './styles';

const ACTIVE_PILL_CLS =
  'shrink-0 px-2.5 py-0.5 rounded-full border border-[#006cec]/45 bg-white shadow-sm dark:border-[#5ca9ff]/55 dark:bg-[#1e293b]';

const SIBLING_PILL_CLS =
  'shrink-0 px-2.5 py-0.5 rounded-full border border-[#151618]/12 bg-white/55 hover:bg-white/85 dark:border-white/12 dark:bg-white/6 dark:hover:bg-white/12';

const PILL_CLS =
  'shrink-0 px-2.5 py-0.5 rounded-full border border-[#151618]/10 bg-white/60 data-[active]:bg-[#006cec]/16 data-[active]:border-[#006cec]/40 dark:bg-white/8 dark:border-white/12';

/**
 * Stacked/layered context tool switcher.
 * Renders subtle peek-out sibling card layers behind the active tool pill and an
 * explicit Tab ⇄ keycap whenever >= 2 tools participate in the active context ring.
 */
export function ModePills() {
  const hasMultiple = model.mode_pills.len().gt(1);
  const hasThreePlus = model.mode_pills.len().gt(2);

  return model.mode_pills
    .isEmpty()
    .not()
    .branch(
      hasMultiple.branch(
        <Row
          data-testid="spark-mode-pills"
          data-stacked="true"
          class="w-full px-4 pb-2.5 pt-0.5 gap-2 items-center"
        >
          <Container class="shrink-0">
            <StackIcon className="size-3.5 text-[#005cd4] dark:text-[#66b1ff]" />
          </Container>

          <Row class="shrink-0 gap-1.5 items-center">
            {model.mode_pills.each(
              pill =>
                pill.active.branch(
                  <Stack data-testid="spark-mode-stack" class="shrink-0">
                    {hasThreePlus.branch(
                      <Container class="pt-1 pl-1.5 w-full h-full">
                        <Container class="w-full h-full rounded-full border border-[#151618]/10 bg-[#dfe4ec]/85 dark:border-white/10 dark:bg-white/5" />
                      </Container>,
                    )}
                    <Container class="pt-0.5 pl-0.5 pr-0.5 pb-0.5 w-full h-full">
                      <Container class="w-full h-full rounded-full border border-[#151618]/15 bg-[#edf0f5]/95 dark:border-white/16 dark:bg-white/10" />
                    </Container>
                    <Container class="pb-1 pr-1.5">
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
                            {pill.label}
                          </Text>
                        </Row>
                      </Button>
                    </Container>
                  </Stack>,
                  <Button
                    data-testid="spark-mode-pill"
                    data-active={pill.active}
                    class={SIBLING_PILL_CLS}
                    onClick={actions.selectMode(pill.id)}
                  >
                    <Text
                      data-testid="spark-mode-pill-label"
                      style={{ fontFamily: geist }}
                      class="text-[12px] font-medium whitespace-nowrap text-[#4a4e57] dark:text-[#b4b9c4]"
                    >
                      {pill.label}
                    </Text>
                  </Button>,
                ),
              { key: pill => pill.id },
            )}
          </Row>

          <Tooltip content="Cycle context tools (Tab / Shift+Tab)">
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

          <Text
            data-testid="spark-mode-count"
            style={{ fontFamily: geistMono }}
            class="shrink-0 text-[10px] font-medium whitespace-nowrap text-[#6b707a] dark:text-[#8f95a3]"
          >
            {model.mode_pills.len()} tools
          </Text>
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
                  {pill.label}
                </Text>
              </Button>
            ),
            { key: pill => pill.id },
          )}
        </Row>,
      ),
    );
}
