import { Button, Container, Row, Text } from '@draki/core';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';

export function QueryPathPill() {
  return model.context_path_pill
    .isEmpty()
    .not()
    .branch(
      <Container
        data-testid="spark-path-pill"
        class="shrink-0 max-w-[170px] overflow-hidden px-2 py-0.5 rounded-full bg-[#f59e0b]/14 border border-[#f59e0b]/35"
      >
        <Row class="w-full min-w-0 gap-1 items-center">
          <Text
            data-testid="spark-path-pill-text"
            style={{ fontFamily: geist }}
            class="flex-1 min-w-0 truncate text-[12px] font-medium text-[#9a5b00] dark:text-[#fbbf24]"
          >
            📁 {model.context_path_pill}
          </Text>
          <Button
            data-testid="spark-path-pill-clear"
            class="shrink-0 px-1 rounded-full"
            onClick={actions.clearContextPath}
          >
            <Text class="text-[11px] text-[#9a5b00] dark:text-[#fbbf24]">
              ×
            </Text>
          </Button>
        </Row>
      </Container>,
    );
}

export function QueryToggles() {
  const showBadge = model.vim_mode.and(model.vim_normal);
  return model.query_toggles
    .isEmpty()
    .not()
    .branch(
      <Row class="shrink-0 gap-1 items-center">
        {model.query_toggles.each(
          (toggle, index) => (
            <Button
              data-testid="spark-query-toggle"
              data-active={toggle.enabled}
              class="shrink-0 px-1.5 py-0.5 rounded-full border border-[#151618]/10 bg-white/70 data-[active]:bg-[#006cec]/16 data-[active]:border-[#006cec]/40 dark:bg-white/8 dark:border-white/12"
              onClick={actions.toggleQueryFlag(index)}
            >
              <Row class="gap-1 items-center">
                {showBadge.branch(
                  <Container class="px-1 rounded-md bg-[#f59e0b]">
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] font-bold text-[#1c1403]"
                    >
                      {toggle.leap_key}
                    </Text>
                  </Container>,
                )}
                <Text
                  data-testid="spark-query-toggle-label"
                  style={{ fontFamily: geistMono }}
                  class="text-[11px] font-semibold whitespace-nowrap text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {toggle.label}
                </Text>
              </Row>
            </Button>
          ),
          { key: toggle => toggle.id },
        )}
      </Row>,
    );
}

export function ModePills() {
  return model.mode_pills
    .isEmpty()
    .not()
    .branch(
      <Row
        data-testid="spark-mode-pills"
        class="w-full px-4 pb-2 gap-1.5 items-center"
      >
        {model.mode_pills.each(
          pill => (
            <Button
              data-testid="spark-mode-pill"
              data-active={pill.active}
              class="shrink-0 px-2.5 py-0.5 rounded-full border border-[#151618]/10 bg-white/60 data-[active]:bg-[#006cec]/16 data-[active]:border-[#006cec]/40 dark:bg-white/8 dark:border-white/12"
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
    );
}
