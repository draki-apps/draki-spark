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
import { GpuiInput } from '@draki/gpui-core';
import { CheckCircleIcon } from '@phosphor-icons/react/dist/ssr/CheckCircle';
import { CheckSquareIcon } from '@phosphor-icons/react/dist/ssr/CheckSquare';
import { CodeIcon } from '@phosphor-icons/react/dist/ssr/Code';
import { ColumnsIcon } from '@phosphor-icons/react/dist/ssr/Columns';
import { CopyIcon } from '@phosphor-icons/react/dist/ssr/Copy';
import { EyeIcon } from '@phosphor-icons/react/dist/ssr/Eye';
import { PlusIcon } from '@phosphor-icons/react/dist/ssr/Plus';
import { PushPinIcon } from '@phosphor-icons/react/dist/ssr/PushPin';
import { PushPinSlashIcon } from '@phosphor-icons/react/dist/ssr/PushPinSlash';
import { XIcon } from '@phosphor-icons/react/dist/ssr/X';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { FOOTER_CHIP, SEG_TAB } from './classes';
import { NotesChecklistBlocks, WebdavStatusPill } from './notes-checklist';
import { NotesSidebar } from './notes-sidebar';

export function NotesDrawer() {
  return (
    <Column class="w-full h-full">
      <Row class="w-full h-[482px]">
        <NotesSidebar />

        <Column class="flex-1 min-w-0 h-full">
          <Row class="w-full px-4 py-2.5 items-center gap-2">
            <Column class="flex-1 min-w-0 gap-0.5">
              <Text
                style={{ fontFamily: geist }}
                class="truncate text-[13.5px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
              >
                {model.active_note_title}
              </Text>
              <Row class="items-center gap-2">
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#005cd4] dark:text-[#66b1ff]"
                >
                  {model.active_note_tags_label}
                </Text>
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#6b7280] dark:text-[#8c93a6]"
                >
                  {model.active_note_slug} · {model.active_note_updated}
                </Text>
              </Row>
            </Column>

            <Row class="shrink-0 items-center gap-1">
              <Button
                data-active={model.notes_view_mode.eq('preview')}
                onClick={actions.setNotesViewMode('preview')}
                class={SEG_TAB}
              >
                <Row class="items-center gap-1">
                  <EyeIcon className="size-3.5 text-[#4b5563] dark:text-[#cbd5e1]" />
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
                  >
                    Preview
                  </Text>
                </Row>
              </Button>
              <Button
                data-active={model.notes_view_mode.eq('split')}
                onClick={actions.setNotesViewMode('split')}
                class={SEG_TAB}
              >
                <Row class="items-center gap-1">
                  <ColumnsIcon className="size-3.5 text-[#4b5563] dark:text-[#cbd5e1]" />
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
                  >
                    Split
                  </Text>
                </Row>
              </Button>
              <Button
                data-active={model.notes_view_mode.eq('raw')}
                onClick={actions.setNotesViewMode('raw')}
                class={SEG_TAB}
              >
                <Row class="items-center gap-1">
                  <CodeIcon className="size-3.5 text-[#4b5563] dark:text-[#cbd5e1]" />
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
                  >
                    Raw
                  </Text>
                </Row>
              </Button>
            </Row>

            <Button
              onClick={actions.togglePinNote(model.active_note_id)}
              class={FOOTER_CHIP}
            >
              {model.active_note_pinned.branch(
                <PushPinIcon
                  weight="fill"
                  className="size-3.5 text-[#005cd4] dark:text-[#66b1ff]"
                />,
                <PushPinSlashIcon className="size-3.5 text-[#6b7280] dark:text-[#9ca3af]" />,
              )}
            </Button>

            <Button onClick={actions.copyActiveNote} class={FOOTER_CHIP}>
              <CopyIcon className="size-3.5 text-[#374151] dark:text-[#cbd5e1]" />
            </Button>

            <Button
              onClick={batch(actions.closeNotesDrawer, focus('preview-query'))}
              class={FOOTER_CHIP}
            >
              <XIcon className="size-3.5 text-[#374151] dark:text-[#cbd5e1]" />
            </Button>
          </Row>

          <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />

          <Container class="w-full px-4 py-2 bg-black/[0.02] dark:bg-white/[0.02]">
            <Row class="w-full items-center gap-2">
              <PlusIcon className="size-3.5 shrink-0 text-[#005cd4] dark:text-[#66b1ff]" />
              <GpuiInput
                id="notes-quick-input"
                value={model.notes_quick_input}
                onChange={actions.setNotesQuickInput}
                onSubmit={actions.submitNotesQuickTask}
                placeholder="Append interactive checklist task (- [ ] ...) and press Enter..."
                appearance={false}
                bordered={false}
                style={{ fontFamily: geist, fontSize: 12.5 }}
                class="flex-1 min-w-0 px-0 py-0 bg-transparent border-0"
              />
              <Button
                onClick={actions.submitNotesQuickTask}
                class={FOOTER_CHIP}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#111318] dark:text-[#eceef4]"
                >
                  Add Task
                </Text>
              </Button>
            </Row>
          </Container>

          <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />

          {model.notes_view_mode.eq('preview').branch(
            <ScrollArea class="w-full flex-1 min-h-0 p-4">
              <NotesChecklistBlocks blocks={model.active_note_blocks} />
            </ScrollArea>,
            model.notes_view_mode.eq('raw').branch(
              <Container class="w-full flex-1 min-h-0 bg-black/[0.025] dark:bg-black/25">
                <ScrollArea class="w-full h-full p-4">
                  <Text
                    style={{ fontFamily: geistMono }}
                    class="text-[11.5px] text-[#1f2937] dark:text-[#d5dae6]"
                  >
                    {model.active_note_raw}
                  </Text>
                </ScrollArea>
              </Container>,
              <Row class="w-full flex-1 min-h-0">
                <Container class="w-[270px] h-full bg-black/[0.025] dark:bg-black/25">
                  <ScrollArea class="w-full h-full p-3.5">
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] text-[#1f2937] dark:text-[#d5dae6]"
                    >
                      {model.active_note_raw}
                    </Text>
                  </ScrollArea>
                </Container>
                <Container class="w-[1px] h-full bg-black/8 dark:bg-white/10" />
                <ScrollArea class="flex-1 min-w-0 h-full p-3.5">
                  <NotesChecklistBlocks blocks={model.active_note_blocks} />
                </ScrollArea>
              </Row>,
            ),
          )}
        </Column>
      </Row>

      <Container class="w-full h-[1px] bg-black/8 dark:bg-white/10" />
      <Container class="w-full h-[33px] px-4 bg-[#f2f4f8]/80 dark:bg-[#0b0d13]/80">
        <Row class="w-full h-full items-center gap-2.5">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
          >
            {model.active_note_words_label}
          </Text>
          <Container class="px-1.5 py-0.5 rounded bg-[#006cec]/10 dark:bg-[#2b8cff]/18 border border-[#006cec]/20 dark:border-[#5ca9ff]/28">
            <Row class="items-center gap-1">
              <CheckSquareIcon className="size-3 text-[#005cd4] dark:text-[#66b1ff]" />
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-medium text-[#005cd4] dark:text-[#8ec4ff]"
              >
                {model.active_note_tasks_label}
              </Text>
            </Row>
          </Container>
          <Row class="items-center gap-1">
            <CheckCircleIcon
              weight="fill"
              className="size-3 text-[#16a34a] dark:text-[#4ade80]"
            />
            <Text
              style={{ fontFamily: geist }}
              class="text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
            >
              Auto-saved
            </Text>
          </Row>
          <Spacer />
          <WebdavStatusPill />
        </Row>
      </Container>
    </Column>
  );
}
