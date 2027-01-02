import { Button, Container, Row, Stack, Text } from '@draki/core';
import { ArrowsLeftRightIcon } from '@phosphor-icons/react/dist/ssr/ArrowsLeftRight';
import { StackIcon } from '@phosphor-icons/react/dist/ssr/Stack';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { ACTIVE_MODE_PILL, KBD_MODE_CHIP, SIBLING_MODE_PILL } from './classes';

/**
 * Stacked layered context tool switcher matching `ui/launcher/context-switcher.tsx`.
 * Renders peek-out sibling deck layers behind the active pill and an explicit `Tab ⇄` chip.
 */
export function ModePills() {
  return model.has_mode_pills.branch(
    <Row class="w-full px-4 pb-2 pt-0.5 gap-2 items-center">
      <Container class="shrink-0">
        <StackIcon className="size-3.5 text-[#005cd4] dark:text-[#66b1ff]" />
      </Container>

      <Row class="shrink-0 gap-1.5 items-center">
        {model.mode_pills.each(pill =>
          pill.active.branch(
            <Stack class="shrink-0">
              {model.has_three_mode_pills.branch(
                <Container class="pt-1 pl-1.5 w-full h-full">
                  <Container class="w-full h-full rounded-full border border-[#151618]/10 bg-[#dfe4ec]/85 dark:border-white/10 dark:bg-white/5" />
                </Container>,
                <Container />,
              )}
              <Container class="pt-0.5 pl-0.5 pr-0.5 pb-0.5 w-full h-full">
                <Container class="w-full h-full rounded-full border border-[#151618]/15 bg-[#edf0f5]/95 dark:border-white/16 dark:bg-white/10" />
              </Container>
              <Container class="pb-1 pr-1.5">
                <Button
                  data-active={pill.active}
                  class={ACTIVE_MODE_PILL}
                  onClick={actions.selectMode(pill.id)}
                >
                  <Row class="gap-1.5 items-center">
                    <Container class="w-1.5 h-1.5 rounded-full bg-[#006cec] dark:bg-[#5ca9ff]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11.5px] font-semibold text-[#0d0e10] dark:text-[#f8fafc]"
                    >
                      {pill.label}
                    </Text>
                  </Row>
                </Button>
              </Container>
            </Stack>,
            <Button
              data-active={pill.active}
              class={SIBLING_MODE_PILL}
              onClick={actions.selectMode(pill.id)}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[11.5px] font-medium text-[#4a4e57] dark:text-[#b4b9c4]"
              >
                {pill.label}
              </Text>
            </Button>,
          ),
        )}
      </Row>

      <Button class={KBD_MODE_CHIP} onClick={actions.cycleModeNext}>
        <Row class="gap-1 items-center">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10px] font-semibold text-[#1f2937] dark:text-[#dce2f0]"
          >
            Tab
          </Text>
          <ArrowsLeftRightIcon className="size-3 text-[#005cd4] dark:text-[#66b1ff]" />
        </Row>
      </Button>

      <Text
        style={{ fontFamily: geistMono }}
        class="shrink-0 text-[10px] font-medium text-[#6b707a] dark:text-[#8f95a3]"
      >
        {model.mode_count_label}
      </Text>
    </Row>,
    <Container />,
  );
}
