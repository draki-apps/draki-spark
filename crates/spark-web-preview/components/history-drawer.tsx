import {
  Button,
  batch,
  Column,
  Container,
  focus,
  RichText,
  Row,
  ScrollArea,
  Spacer,
  Span,
  snapToEnd,
  Text,
} from '@draki/core';
import { GpuiInput } from '@draki/gpui-core';
import { ArrowElbowDownLeftIcon } from '@phosphor-icons/react/dist/ssr/ArrowElbowDownLeft';
import { ClockCounterClockwiseIcon } from '@phosphor-icons/react/dist/ssr/ClockCounterClockwise';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import {
  actions,
  type HistoryHitDisplayExpr,
  model,
} from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { FOOTER_CHIP, ROW_CLS } from './classes';

const MATCH_SPAN_CLS =
  'font-bold text-[#005cd4] dark:text-[#66b1ff] bg-[#006cec]/15 dark:bg-[#2b8cff]/28';

function renderHistoryRow(hit: HistoryHitDisplayExpr) {
  return (
    <Button
      data-active={hit.is_selected}
      onClick={batch(
        actions.historySelectId(hit.id),
        focus('preview-query'),
        snapToEnd('preview-query'),
      )}
      class={ROW_CLS}
    >
      <Row class="w-full items-center gap-2">
        <ClockCounterClockwiseIcon className="size-3.5 shrink-0 text-[#005cd4] dark:text-[#66b1ff]" />
        <Column class="flex-1 min-w-0 gap-0.5 overflow-hidden">
          <RichText
            style={{ fontFamily: geistMono }}
            class="w-full truncate whitespace-nowrap text-[12px] text-[#111318] dark:text-[#f2f4f8]"
          >
            {hit.s0}
            <Span class={MATCH_SPAN_CLS}>{hit.m0}</Span>
            {hit.s1}
            <Span class={MATCH_SPAN_CLS}>{hit.m1}</Span>
            {hit.s2}
            <Span class={MATCH_SPAN_CLS}>{hit.m2}</Span>
            {hit.s3}
            <Span class={MATCH_SPAN_CLS}>{hit.m3}</Span>
            {hit.s4}
          </RichText>
          <Text
            style={{ fontFamily: geist }}
            class="text-[10px] text-[#5a5c60] dark:text-[#8c93a6]"
          >
            {hit.category} · {hit.age_label}
          </Text>
        </Column>

        <Container class="shrink-0 px-1.5 py-0.5 rounded bg-[#006cec]/10 dark:bg-[#2b8cff]/18">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[9.5px] font-semibold text-[#005cd4] dark:text-[#8ec4ff]"
          >
            {hit.match_badge}
          </Text>
        </Container>

        <Container class="shrink-0 px-1.5 py-0.5 rounded bg-black/5 dark:bg-white/8">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[9.5px] text-[#4b5563] dark:text-[#b4bccd]"
          >
            {hit.count_label}
          </Text>
        </Container>
      </Row>
    </Button>
  );
}

export function HistoryDrawer() {
  const restoreAndClose = batch(
    actions.closeHistoryRestore,
    focus('preview-query'),
    snapToEnd('preview-query'),
  );
  const confirmAndClose = batch(
    actions.historyConfirm,
    focus('preview-query'),
    snapToEnd('preview-query'),
  );

  return (
    <Column class="w-full h-full">
      <Row class="w-full px-4 py-2.5 items-center gap-2.5">
        <Container class="shrink-0 px-2.5 py-1 rounded-full bg-[#2b8cff]/18 border border-[#2b8cff]/35">
          <Row class="items-center gap-1.5">
            <ClockCounterClockwiseIcon className="size-3.5 text-[#1d4ed8] dark:text-[#93c5fd]" />
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[11px] font-semibold text-[#1d4ed8] dark:text-[#93c5fd]"
            >
              Ctrl+R History
            </Text>
          </Row>
        </Container>

        <Container class="flex-1 min-w-0 px-2.5 rounded-full bg-black/[0.035] dark:bg-white/[0.06] border border-black/8 dark:border-white/10">
          <GpuiInput
            id="preview-history-query"
            value={model.history_search_query}
            onChange={actions.setHistorySearchQuery}
            onSubmit={confirmAndClose}
            placeholder="Fuzzy search query history (try: sum, wrk, v0.4, cargo, ollama)..."
            appearance={false}
            bordered={false}
            style={{ fontFamily: geist, fontSize: 13.5 }}
            class="w-full px-0 py-0 bg-transparent border-0"
          />
        </Container>

        <Text
          style={{ fontFamily: geistMono }}
          class="shrink-0 text-[11px] text-[#6b7280] dark:text-[#8c93a6]"
        >
          {model.history_count_label}
        </Text>

        <Button onClick={restoreAndClose} class={FOOTER_CHIP}>
          <Row class="items-center gap-1">
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] font-semibold text-[#374151] dark:text-[#cbd5e1]"
            >
              Esc
            </Text>
            <Text
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium text-[#111318] dark:text-[#eceef4]"
            >
              Restore
            </Text>
            <XIcon className="size-3 text-[#6b7280] dark:text-[#9ca3af]" />
          </Row>
        </Button>
      </Row>

      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />

      <Row class="w-full h-[424px]">
        <ScrollArea class="w-[456px] h-full p-2">
          <Column class="w-full gap-1">
            {model.history_hits.each(hit => renderHistoryRow(hit), {
              key: hit => hit.id,
            })}
          </Column>
        </ScrollArea>

        <Container class="w-[1px] h-full bg-black/8 dark:bg-white/10" />

        <Container class="flex-1 min-w-0 h-full p-4 bg-black/[0.02] dark:bg-white/[0.02]">
          <Column class="w-full h-full gap-3">
            <Column class="w-full gap-1">
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-semibold text-[#005cd4] dark:text-[#66b1ff]"
              >
                SELECTED HISTORY ENTRY
              </Text>
              <Container class="w-full p-3 rounded-xl bg-white/80 dark:bg-white/6 border border-black/10 dark:border-white/12">
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[13px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                >
                  {model.history_preview_query}
                </Text>
              </Container>
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10.5px] text-[#6b7280] dark:text-[#8c93a6]"
              >
                {model.history_preview_meta}
              </Text>
            </Column>

            <Container class="w-full p-3 rounded-xl bg-white/65 dark:bg-white/4 border border-black/8 dark:border-white/10">
              <Column class="w-full gap-1.5">
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11.5px] text-[#374151] dark:text-[#d5dae6]"
                >
                  {model.history_preview_summary}
                </Text>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10.5px] text-[#6b7280] dark:text-[#8c93a6]"
                >
                  Pre-Ctrl+R draft:{' '}
                  {model.history_restore_query
                    .isEmpty()
                    .select('(empty)', model.history_restore_query)}
                </Text>
              </Column>
            </Container>

            <Spacer />

            <Row class="w-full items-center gap-2">
              <Button
                onClick={confirmAndClose}
                class="px-3 py-1.5 rounded-lg bg-[#006cec] hover:bg-[#005cd4] dark:bg-[#2b8cff] dark:hover:bg-[#3b98ff]"
              >
                <Row class="items-center gap-1.5">
                  <ArrowElbowDownLeftIcon className="size-3.5 text-white" />
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11.5px] font-semibold text-white"
                  >
                    Load Query (Enter)
                  </Text>
                </Row>
              </Button>
              <Button onClick={restoreAndClose} class={FOOTER_CHIP}>
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11.5px] font-medium text-[#111318] dark:text-[#eceef4]"
                >
                  Cancel &amp; Restore (Esc)
                </Text>
              </Button>
            </Row>
          </Column>
        </Container>
      </Row>

      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
      <Row class="w-full px-4 py-2 items-center gap-2">
        <Text
          style={{ fontFamily: geistMono }}
          class="text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
        >
          {model.toast}
        </Text>
        <Spacer />
        <Text
          style={{ fontFamily: geistMono }}
          class="text-[10px] text-[#6b7280] dark:text-[#8c93a6]"
        >
          Ctrl+R next · ArrowUp/Down select · Enter load · Esc restore draft
        </Text>
      </Row>
    </Column>
  );
}
