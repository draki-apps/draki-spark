import {
  Button,
  Column,
  Container,
  Row,
  ScrollArea,
  Show,
  Spacer,
  Text,
} from '@draki/core';
import { GpuiInput } from '@draki/gpui-core';
import { CheckSquareIcon } from '@phosphor-icons/react/dist/ssr/CheckSquare';
import { MagnifyingGlassIcon } from '@phosphor-icons/react/dist/ssr/MagnifyingGlass';
import { NotebookIcon } from '@phosphor-icons/react/dist/ssr/Notebook';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { PushPinIcon } from '@phosphor-icons/react/dist/ssr/PushPin';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import {
  actions,
  model,
  type NoteCardDisplayExpr,
} from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { NOTE_SIDEBAR_CARD, TAG_FILTER_CHIP } from './classes';

function renderSidebarCard(note: NoteCardDisplayExpr) {
  return (
    <Button
      data-active={note.is_active}
      onClick={actions.selectNote(note.id)}
      class={NOTE_SIDEBAR_CARD}
    >
      <Column class="w-full gap-1">
        <Row class="w-full items-center gap-1.5">
          <Text
            style={{ fontFamily: geist }}
            class="flex-1 min-w-0 truncate text-[12px] font-semibold text-[#111318] dark:text-[#f2f4f8]"
          >
            {note.title}
          </Text>
          {note.pinned.branch(
            <PushPinIcon
              weight="fill"
              className="size-3 shrink-0 text-[#005cd4] dark:text-[#66b1ff]"
            />,
            <Container />,
          )}
        </Row>
        <Text
          style={{ fontFamily: geist }}
          class="w-full truncate text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
        >
          {note.snippet}
        </Text>
        <Row class="w-full items-center gap-1.5">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[9.5px] text-[#6b7280] dark:text-[#7c8496]"
          >
            {note.updated_label}
          </Text>
          {note.primary_tag
            .isEmpty()
            .not()
            .branch(
              <Text
                style={{ fontFamily: geistMono }}
                class="truncate text-[9.5px] font-medium text-[#005cd4] dark:text-[#66b1ff]"
              >
                {note.primary_tag}
              </Text>,
              <Container />,
            )}
          <Spacer />
          {note.tasks_badge
            .isEmpty()
            .not()
            .branch(
              <Row class="shrink-0 items-center gap-0.5">
                <CheckSquareIcon className="size-3 text-[#6b7280] dark:text-[#8c93a6]" />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[9.5px] text-[#4b5563] dark:text-[#9ca3af]"
                >
                  {note.tasks_badge}
                </Text>
              </Row>,
              <Container />,
            )}
        </Row>
      </Column>
    </Button>
  );
}

export function NotesSidebar() {
  const hasFilters = model.notes_filter_query
    .isEmpty()
    .not()
    .or(model.notes_active_tag.isEmpty().not());

  return (
    <Container class="w-[248px] h-full bg-[#eef1f6]/85 dark:bg-[#0b0d13]/85 border-r border-black/8 dark:border-white/10">
      <Column class="w-full h-full">
        <Column class="w-full px-3 pt-3 pb-2 gap-2">
          <Row class="w-full items-center gap-1.5">
            <NotebookIcon
              weight="duotone"
              className="size-4 text-[#005cd4] dark:text-[#66b1ff]"
            />
            <Text
              style={{ fontFamily: geist }}
              class="text-[12.5px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
            >
              Quick Notes
            </Text>
            <Spacer />
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#6b7280] dark:text-[#8c93a6]"
            >
              {model.notes_total_label}
            </Text>
            <Button
              onClick={actions.createDemoNote}
              class="px-2 py-0.5 rounded-md bg-[#006cec] hover:bg-[#005cd4] dark:bg-[#2b8cff] dark:hover:bg-[#3b98ff]"
            >
              <Row class="items-center gap-1">
                <PlusIcon weight="bold" className="size-3 text-white" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[10.5px] font-semibold text-white"
                >
                  New
                </Text>
              </Row>
            </Button>
          </Row>

          <Container class="w-full px-2 py-0.5 rounded-lg bg-white/85 dark:bg-white/6 border border-black/10 dark:border-white/10">
            <Row class="w-full items-center gap-1.5">
              <MagnifyingGlassIcon className="size-3.5 shrink-0 text-[#6b7280] dark:text-[#8c93a6]" />
              <GpuiInput
                id="notes-filter-query"
                value={model.notes_filter_query}
                onChange={actions.setNotesFilter}
                placeholder="Filter notes or #tags..."
                appearance={false}
                bordered={false}
                style={{ fontFamily: geist, fontSize: 12 }}
                class="flex-1 min-w-0 px-0 py-0 bg-transparent border-0"
              />
              {hasFilters.branch(
                <Button
                  onClick={actions.clearNotesFilters}
                  class="p-0.5 rounded-full hover:bg-black/8 dark:hover:bg-white/12"
                >
                  <XIcon className="size-3 text-[#6b7280] dark:text-[#9ca3af]" />
                </Button>,
                <Container />,
              )}
            </Row>
          </Container>

          <Row class="w-full flex-wrap items-center gap-1">
            <Button
              data-active={model.notes_active_tag.isEmpty()}
              onClick={actions.clearNotesFilters}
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
                  data-active={chip.active}
                  onClick={actions.toggleNotesTag(chip.tag)}
                  class={TAG_FILTER_CHIP}
                >
                  <Row class="items-center gap-1">
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] font-medium text-[#005cd4] dark:text-[#8ec4ff]"
                    >
                      {chip.tag}
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[9px] text-[#6b7280] dark:text-[#8c93a6]"
                    >
                      {chip.count_label}
                    </Text>
                  </Row>
                </Button>
              ),
              { key: chip => chip.tag },
            )}
          </Row>
        </Column>

        <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />

        <ScrollArea class="w-full flex-1 min-h-0 p-2">
          <Column class="w-full gap-2">
            <Show when={model.pinned_notes.isEmpty().not()}>
              <Column class="w-full gap-1">
                <Row class="w-full px-1.5 items-center gap-1">
                  <PushPinIcon
                    weight="fill"
                    className="size-3 text-[#005cd4] dark:text-[#66b1ff]"
                  />
                  <Text
                    style={{ fontFamily: geistMono }}
                    class="text-[9.5px] font-semibold text-[#6b7280] dark:text-[#8c93a6]"
                  >
                    PINNED
                  </Text>
                </Row>
                {model.pinned_notes.each(note => renderSidebarCard(note), {
                  key: note => note.id,
                })}
              </Column>
            </Show>

            <Show when={model.recent_notes.isEmpty().not()}>
              <Column class="w-full gap-1">
                <Row class="w-full px-1.5 items-center">
                  <Text
                    style={{ fontFamily: geistMono }}
                    class="text-[9.5px] font-semibold text-[#6b7280] dark:text-[#8c93a6]"
                  >
                    RECENT
                  </Text>
                </Row>
                {model.recent_notes.each(note => renderSidebarCard(note), {
                  key: note => note.id,
                })}
              </Column>
            </Show>
          </Column>
        </ScrollArea>
      </Column>
    </Container>
  );
}
