import { Button, Container, Row, Text } from '@draki/core';
import { ArrowsLeftRightIcon } from '@phosphor-icons/react/dist/ssr/ArrowsLeftRight';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { ACTIVE_MODE_PILL, KBD_MODE_CHIP, SIBLING_MODE_PILL } from './classes';

export function ModePills() {
  return model.has_mode_pills.branch(
    <Row
      data-testid="spark-mode-pills"
      class="w-full px-4 pb-2.5 pt-0.5 gap-2 items-center overflow-hidden"
    >
      <Row class="shrink-0 gap-1.5 items-center">
        {model.mode_pills.each(
          pill =>
            pill.active.branch(
              <Container data-testid="spark-mode-stack" class="shrink-0">
                <Button
                  data-testid="spark-mode-pill"
                  data-active={pill.active}
                  class={ACTIVE_MODE_PILL}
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
              </Container>,
              <Button
                data-testid="spark-mode-pill"
                data-active={pill.active}
                class={SIBLING_MODE_PILL}
                onClick={actions.selectMode(pill.id)}
              >
                <Text
                  data-testid="spark-mode-pill-label"
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium whitespace-nowrap text-[#4a4e57] dark:text-[#c0c5d0]"
                >
                  {pill.label}
                </Text>
              </Button>,
            ),
          { key: pill => pill.id },
        )}
      </Row>

      <Button
        data-testid="spark-mode-cycle-btn"
        class={KBD_MODE_CHIP}
        onClick={actions.cycleModeNext}
      >
        <Row class="gap-1 items-center">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10px] font-medium whitespace-nowrap text-[#3f4248] dark:text-[#c7cad1]"
          >
            Tab
          </Text>
          <ArrowsLeftRightIcon className="size-3 text-[#005cd4] dark:text-[#66b1ff]" />
        </Row>
      </Button>

      <Text
        data-testid="spark-mode-count"
        style={{ fontFamily: geistMono }}
        class="shrink-0 text-[10px] font-medium whitespace-nowrap text-[#5a5f68] dark:text-[#9ea4b2]"
      >
        {model.mode_count_label}
      </Text>
    </Row>,
    <Container />,
  );
}
