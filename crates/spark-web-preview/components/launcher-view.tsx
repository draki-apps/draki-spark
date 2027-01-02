import {
  Button,
  batch,
  blur,
  Column,
  Container,
  focus,
  RichText,
  Row,
  Show,
  Spacer,
  Span,
  Stack,
  snapToEnd,
  Text,
} from '@draki/core';
import { GpuiInput } from '@draki/gpui-core';
import { Motion, springs } from '@draki/motion';
import { ArrowDownIcon } from '@phosphor-icons/react/dist/ssr/ArrowDown';
import { ArrowUpIcon } from '@phosphor-icons/react/dist/ssr/ArrowUp';
import { ClockCounterClockwiseIcon } from '@phosphor-icons/react/dist/ssr/ClockCounterClockwise';
import { MagnifyingGlassIcon } from '@phosphor-icons/react/dist/ssr/MagnifyingGlass';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { FOOTER_CHIP, GHOST_ACCEPT_CHIP, HIST_KBD_BTN } from './classes';
import { ModePills } from './context-switcher';
import { PreviewPane } from './preview-pane';
import { ResultList } from './result-list';

export function LauncherView() {
  const acceptGhostFlow = batch(
    actions.acceptGhost,
    focus('preview-query'),
    snapToEnd('preview-query'),
  );
  const prevHistFlow = batch(
    actions.historyPrev,
    focus('preview-query'),
    snapToEnd('preview-query'),
  );
  const nextHistFlow = batch(
    actions.historyNext,
    focus('preview-query'),
    snapToEnd('preview-query'),
  );
  const openCtrlRFlow = batch(
    actions.openHistorySearch,
    focus('preview-history-query'),
  );

  return (
    <Column class="w-full h-full">
      <Row class="w-full px-4 py-2.5 items-center gap-2">
        {model.trigger_label
          .isEmpty()
          .not()
          .branch(
            <Motion
              initial={{ opacity: 0, scale: 0.92 }}
              animate={{ opacity: 1, scale: 1 }}
              transition={springs.snappy}
            >
              <Button
                onClick={actions.clearQuery}
                class="shrink-0 px-2.5 py-1 rounded-full bg-[#2b8cff]/18 border border-[#2b8cff]/35"
              >
                <Row class="items-center gap-1.5">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[12px] font-semibold text-[#1d4ed8] dark:text-[#93c5fd]"
                  >
                    {model.trigger_label}
                  </Text>
                  <XIcon className="size-3 text-[#1d4ed8] dark:text-[#93c5fd]" />
                </Row>
              </Button>
            </Motion>,
            <MagnifyingGlassIcon className="size-4 shrink-0 text-[#6b7280] dark:text-[#9ca3af]" />,
          )}

        {/* Zsh-style inline ghost autosuggestion capsule */}
        <Container class="flex-1 min-w-0 px-1.5 rounded-full bg-black/[0.035] dark:bg-white/[0.055] border border-black/8 dark:border-white/10">
          <Row class="w-full items-center gap-1.5">
            <Stack class="flex-1 min-w-0 h-8">
              <Show when={model.has_ghost}>
                <Container class="w-full h-8 px-2.5 overflow-hidden content-center">
                  <RichText
                    style={{ fontFamily: geist }}
                    class="w-full truncate whitespace-nowrap text-[14px]"
                  >
                    <Span class="text-transparent">{model.query}</Span>
                    <Span class="text-[#9ca3af] dark:text-[#646d82]">
                      {model.ghost_suffix}
                    </Span>
                  </RichText>
                </Container>
              </Show>
              <GpuiInput
                id="preview-query"
                value={model.query}
                onChange={actions.setQuery}
                onSubmit={actions.confirmSelected}
                placeholder={model.placeholder}
                disabled={model.vim_normal}
                appearance={false}
                bordered={false}
                style={{ fontFamily: geist, fontSize: 14 }}
                class="w-full px-0 py-0 bg-transparent border-0"
              />
            </Stack>

            <Show when={model.has_ghost}>
              <Button onClick={acceptGhostFlow} class={GHOST_ACCEPT_CHIP}>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] font-semibold text-[#1d4ed8] dark:text-[#8ec4ff]"
                >
                  ⌃E
                </Text>
              </Button>
            </Show>

            <Show when={model.query.isEmpty().not()}>
              <Button
                onClick={actions.clearQuery}
                class="shrink-0 p-1 rounded-full hover:bg-black/8 dark:hover:bg-white/10"
              >
                <XIcon className="size-3 text-[#6b7280] dark:text-[#9ca3af]" />
              </Button>
            </Show>
          </Row>
        </Container>

        {/* Alt+Up/Down draft-preserving history cycle + Ctrl+R fuzzy search */}
        <Row class="shrink-0 items-center gap-1">
          <Button onClick={prevHistFlow} class={HIST_KBD_BTN}>
            <Row class="items-center gap-0.5">
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[9.5px] font-semibold text-[#4b5563] dark:text-[#cbd5e1]"
              >
                ⌥
              </Text>
              <ArrowUpIcon className="size-2.5 text-[#005cd4] dark:text-[#66b1ff]" />
            </Row>
          </Button>
          <Button onClick={nextHistFlow} class={HIST_KBD_BTN}>
            <Row class="items-center gap-0.5">
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[9.5px] font-semibold text-[#4b5563] dark:text-[#cbd5e1]"
              >
                ⌥
              </Text>
              <ArrowDownIcon className="size-2.5 text-[#005cd4] dark:text-[#66b1ff]" />
            </Row>
          </Button>
          <Show when={model.history_cycling}>
            <Container class="px-1.5 py-0.5 rounded bg-[#006cec]/12 dark:bg-[#2b8cff]/20">
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[9.5px] font-semibold text-[#005cd4] dark:text-[#8ec4ff]"
              >
                {model.history_pos_label}
              </Text>
            </Container>
          </Show>
          <Button onClick={openCtrlRFlow} class={HIST_KBD_BTN}>
            <Row class="items-center gap-1">
              <ClockCounterClockwiseIcon className="size-3 text-[#005cd4] dark:text-[#66b1ff]" />
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[9.5px] font-semibold text-[#374151] dark:text-[#cbd5e1]"
              >
                ⌃R
              </Text>
            </Row>
          </Button>
        </Row>

        {model.vim_mode.branch(
          model.vim_normal.branch(
            <Button
              onClick={batch(actions.enterInsert, focus('preview-query'))}
              class="shrink-0 px-2 py-0.5 rounded-md bg-[#f59e0b]/20 border border-[#f59e0b]/40"
            >
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-semibold text-[#b45309] dark:text-[#fcd34d]"
              >
                NORMAL
              </Text>
            </Button>,
            <Button
              onClick={batch(actions.enterNormal, blur())}
              class="shrink-0 px-2 py-0.5 rounded-md bg-[#10b981]/15 border border-[#10b981]/30"
            >
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-semibold text-[#047857] dark:text-[#6ee7b7]"
              >
                INSERT
              </Text>
            </Button>,
          ),
          <Container />,
        )}

        <Text
          style={{ fontFamily: geistMono }}
          class="shrink-0 text-[10.5px] text-[#6b7280] dark:text-[#8c93a6]"
        >
          {model.result_count_label}
        </Text>
      </Row>

      <ModePills />

      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
      <Row class="w-full flex-1 min-h-0">
        <ResultList />
        <Container class="w-[1px] h-full bg-black/8 dark:bg-white/10" />
        <PreviewPane />
      </Row>

      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
      <Row class="w-full px-4 py-2 items-center gap-2">
        <Container class="w-[300px] overflow-hidden">
          <Text
            style={{ fontFamily: geistMono }}
            class="truncate text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
          >
            {model.toast}
          </Text>
        </Container>
        <Spacer />
        <Row class="items-center gap-1.5">
          {model.footer_chips.each(chip => (
            <Button
              onClick={actions.runFooterSlot(chip.slot)}
              class={FOOTER_CHIP}
            >
              <Row class="items-center gap-1.5">
                <Container class="px-1 py-0.5 rounded bg-black/6 dark:bg-white/10">
                  <Text
                    style={{ fontFamily: geistMono }}
                    class="text-[9.5px] font-semibold text-[#374151] dark:text-[#cbd5e1]"
                  >
                    {model.vim_normal.select(chip.vim_key, chip.key)}
                  </Text>
                </Container>
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#111318] dark:text-[#eceef4]"
                >
                  {chip.label}
                </Text>
              </Row>
            </Button>
          ))}
        </Row>
      </Row>
    </Column>
  );
}
