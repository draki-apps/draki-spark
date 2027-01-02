import {
  Button,
  batch,
  blur,
  Column,
  Container,
  focus,
  Row,
  Spacer,
  Text,
} from '@draki/core';
import { KitInput } from '@draki/gpui-kit';
import { Motion, springs } from '@draki/motion';
import { MagnifyingGlassIcon } from '@phosphor-icons/react/dist/ssr/MagnifyingGlass';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { FOOTER_CHIP } from './classes';
import { ModePills } from './context-switcher';
import { PreviewPane } from './preview-pane';
import { ResultList } from './result-list';

export function LauncherView() {
  return (
    <Column class="w-full h-full">
      <Row class="w-full px-4 py-2.5 items-center gap-2.5">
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
                class="px-2.5 py-1 rounded-full bg-[#2b8cff]/18 border border-[#2b8cff]/35"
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
            <MagnifyingGlassIcon className="size-4 text-[#6b7280] dark:text-[#9ca3af]" />,
          )}

        <Container class="w-[500px]">
          <KitInput
            id="preview-query"
            value={model.query}
            onChange={actions.setQuery}
            onSubmit={actions.confirmSelected}
            placeholder={model.placeholder}
            disabled={model.vim_normal}
            style={{ fontFamily: geist, fontSize: 15 }}
            className="w-full bg-transparent border-0"
          />
        </Container>

        <Spacer />

        {model.vim_mode.branch(
          model.vim_normal.branch(
            <Button
              onClick={batch(actions.enterInsert, focus('preview-query'))}
              class="px-2 py-0.5 rounded-md bg-[#f59e0b]/20 border border-[#f59e0b]/40"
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
              class="px-2 py-0.5 rounded-md bg-[#10b981]/15 border border-[#10b981]/30"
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
          class="text-[11px] text-[#6b7280] dark:text-[#8c93a6]"
        >
          {model.result_count_label}
        </Text>

        {model.query
          .isEmpty()
          .not()
          .branch(
            <Button
              onClick={actions.clearQuery}
              class="p-1 rounded-full hover:bg-black/8 dark:hover:bg-white/10"
            >
              <XIcon className="size-3.5 text-[#6b7280] dark:text-[#9ca3af]" />
            </Button>,
            <Container />,
          )}
      </Row>

      <ModePills />

      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
      <Row class="w-full h-[386px]">
        <ResultList />
        <Container class="w-[1px] h-[386px] bg-black/8 dark:bg-white/10" />
        <PreviewPane />
      </Row>

      <Spacer />

      {/* Footer Action Slots (Alt+1..5 / Vim A S D F G) + Status */}
      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
      <Row class="w-full px-4 py-2 items-center gap-2">
        <Container class="w-[290px] overflow-hidden">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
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
                  {model.vim_normal.branch(
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[9.5px] font-semibold text-[#374151] dark:text-[#cbd5e1]"
                    >
                      {chip.vim_key}
                    </Text>,
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[9.5px] font-semibold text-[#374151] dark:text-[#cbd5e1]"
                    >
                      {chip.key}
                    </Text>,
                  )}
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
