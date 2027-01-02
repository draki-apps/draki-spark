import {
  Button,
  batch,
  Column,
  Container,
  focus,
  Row,
  ScrollArea,
  Spacer,
  Text,
} from '@draki/core';
import { ArrowsOutSimpleIcon } from '@phosphor-icons/react/dist/ssr/ArrowsOutSimple';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { PushPinIcon } from '@phosphor-icons/react/dist/ssr/PushPin';
import { PushPinSlashIcon } from '@phosphor-icons/react/dist/ssr/PushPinSlash';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { FOOTER_CHIP, TAG_FILTER_CHIP } from './classes';
import { NotesChecklistBlocks, WebdavStatusPill } from './notes-checklist';

function renderInteractiveNotePreview() {
  return (
    <Column class="w-full h-full">
      <Row class="w-full px-4 pt-2.5 pb-2 items-center gap-2">
        <Column class="flex-1 min-w-0 gap-0.5">
          <Text
            style={{ fontFamily: geist }}
            class="truncate text-[13px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
          >
            {model.preview_title}
          </Text>
          <Text
            style={{ fontFamily: geistMono }}
            class="truncate text-[10px] text-[#6b7280] dark:text-[#8c93a6]"
          >
            {model.preview_note_tasks_label} · {model.preview_subtitle}
          </Text>
        </Column>

        <Button
          onClick={actions.togglePinNote(model.preview_note_id)}
          class={FOOTER_CHIP}
        >
          <Row class="items-center gap-1">
            {model.preview_note_pinned.branch(
              <PushPinIcon
                weight="fill"
                className="size-3 text-[#005cd4] dark:text-[#66b1ff]"
              />,
              <PushPinSlashIcon className="size-3 text-[#6b7280] dark:text-[#9ca3af]" />,
            )}
            <Text
              style={{ fontFamily: geist }}
              class="text-[10.5px] font-medium text-[#111318] dark:text-[#eceef4]"
            >
              {model.preview_note_pinned.select('Pinned', 'Pin')}
            </Text>
          </Row>
        </Button>

        <Button
          onClick={batch(
            actions.openNotesForActive,
            focus('notes-quick-input'),
          )}
          class="shrink-0 px-2 py-1 rounded-lg bg-[#006cec] hover:bg-[#005cd4] dark:bg-[#2b8cff] dark:hover:bg-[#3b98ff]"
        >
          <Row class="items-center gap-1">
            <ArrowsOutSimpleIcon className="size-3 text-white" />
            <Text
              style={{ fontFamily: geist }}
              class="text-[10.5px] font-semibold text-white"
            >
              Scratchpad
            </Text>
          </Row>
        </Button>
      </Row>

      <Row class="w-full px-4 pb-2 items-center gap-1 flex-wrap">
        <Button
          onClick={actions.applyLauncherNoteTag('')}
          class={TAG_FILTER_CHIP}
        >
          <Text
            style={{ fontFamily: geist }}
            class="text-[10px] font-medium text-[#151821] dark:text-[#e2e5ec]"
          >
            All
          </Text>
        </Button>
        {model.note_tag_chips.each(
          chip => (
            <Button
              data-active={model.query.contains(chip.tag)}
              onClick={actions.applyLauncherNoteTag(chip.tag)}
              class={TAG_FILTER_CHIP}
            >
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-medium text-[#005cd4] dark:text-[#8ec4ff]"
              >
                {chip.tag}
              </Text>
            </Button>
          ),
          { key: chip => chip.tag },
        )}
        <Spacer />
        <WebdavStatusPill compact />
      </Row>

      <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />

      <ScrollArea class="w-full flex-1 min-h-0 p-3.5">
        <NotesChecklistBlocks blocks={model.preview_note_blocks} />
      </ScrollArea>
    </Column>
  );
}

export function PreviewPane() {
  return (
    <Container class="w-[453px] h-full bg-black/[0.02] dark:bg-white/[0.02]">
      {model.preview_note_id
        .isEmpty()
        .not()
        .branch(
          renderInteractiveNotePreview(),
          <Column class="w-full h-full">
            {model.breadcrumbs
              .isEmpty()
              .not()
              .branch(
                <Column class="w-full">
                  <Row class="w-full px-4 py-1.5 items-center gap-1">
                    {model.breadcrumbs.each(crumb => (
                      <Row class="items-center gap-1">
                        <Button
                          onClick={actions.openBreadcrumb(crumb.target_query)}
                          class="px-1.5 py-0.5 rounded hover:bg-black/6 dark:hover:bg-white/10"
                        >
                          <Text
                            style={{ fontFamily: geistMono }}
                            class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                          >
                            {crumb.label}
                          </Text>
                        </Button>
                        <CaretRightIcon className="size-3 text-[#9ca3af]" />
                      </Row>
                    ))}
                  </Row>
                  <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />
                </Column>,
                <Container />,
              )}

            <Row class="w-full px-4 pt-3 pb-2 items-center gap-3">
              {model.preview_swatch
                .isEmpty()
                .not()
                .branch(
                  <Container
                    class="w-9 h-9 rounded-xl border border-black/15 dark:border-white/20"
                    style={{ backgroundColor: model.preview_swatch }}
                  />,
                  <Container />,
                )}
              <Column class="gap-0.5">
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13.5px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
                >
                  {model.preview_title}
                </Text>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10.5px] text-[#6b7280] dark:text-[#8c93a6]"
                >
                  {model.preview_subtitle}
                </Text>
              </Column>
            </Row>
            <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />

            <ScrollArea class="w-full flex-1 min-h-0 p-4">
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[11.5px] text-[#1f2937] dark:text-[#d5dae6]"
              >
                {model.preview_body}
              </Text>
            </ScrollArea>
          </Column>,
        )}
    </Container>
  );
}
