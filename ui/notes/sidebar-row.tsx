import { Button, Column, Container, Row, Spacer, Text } from '@draki/core';
import {
  CalendarCheckIcon,
  CheckSquareIcon,
  PushPinIcon,
  WarningCircleIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import type { SparkI18nHandle } from '../../app/i18n.ts';
import {
  actions,
  model,
  type NoteRowDisplayExpr,
} from '../../app/notes/.draki/page.gen';
import { ACCENT, INK, MUTED, NOTE_ROW, SUBTLE } from './styles';

export function renderNoteCard(
  note: NoteRowDisplayExpr,
  t: SparkI18nHandle['t'],
) {
  const isActive = model.active_note_id.eq(note.id);
  return (
    <Button
      data-testid="spark-notes-row"
      data-active={isActive}
      class={NOTE_ROW}
      onClick={actions.selectNote(note.id)}
    >
      <Column class="w-full gap-1">
        <Row class="w-full gap-1.5 items-center">
          {note.is_daily.branch(
            <CalendarCheckIcon className={`size-3.5 shrink-0 ${ACCENT}`} />,
          )}
          <Text
            data-testid="spark-notes-row-title"
            style={{ fontFamily: geist }}
            class={`flex-1 min-w-0 truncate text-[12.5px] font-semibold ${INK}`}
          >
            {note.title}
          </Text>
          {note.is_conflict.branch(
            <Container
              data-testid="spark-notes-row-conflict"
              class="shrink-0 px-1.5 py-0.5 rounded-md bg-[#fff7ed] dark:bg-[#f59e0b]/18 border border-[#f59e0b]/35"
            >
              <Row class="gap-1 items-center">
                <WarningCircleIcon className="size-3 text-[#c46a00] dark:text-[#fbbf24]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[9.5px] font-semibold text-[#9a4e00] dark:text-[#fbbf24]"
                >
                  {t('notes.conflictBadge')}
                </Text>
              </Row>
            </Container>,
          )}
          {note.pinned.branch(
            <PushPinIcon
              weight="fill"
              className={`size-3 shrink-0 ${ACCENT}`}
            />,
          )}
        </Row>
        <Text
          style={{ fontFamily: geist }}
          class={`w-full truncate text-[11px] ${MUTED}`}
        >
          {note.preview.isEmpty().select(t('notes.emptySnippet'), note.preview)}
        </Text>
        <Row class="w-full gap-1.5 items-center">
          <Text
            style={{ fontFamily: geistMono }}
            class={`text-[10px] ${SUBTLE}`}
          >
            {note.relative_time}
          </Text>
          {note.primary_tag
            .isEmpty()
            .not()
            .branch(
              <Text
                style={{ fontFamily: geistMono }}
                class={`truncate text-[10px] font-medium ${ACCENT}`}
              >
                {note.primary_tag}
              </Text>,
            )}
          <Spacer />
          {note.tasks_badge
            .isEmpty()
            .not()
            .branch(
              <Row class="shrink-0 gap-0.5 items-center">
                <CheckSquareIcon className={`size-3 ${SUBTLE}`} />
                <Text
                  style={{ fontFamily: geistMono }}
                  class={`text-[10px] ${SUBTLE}`}
                >
                  {note.tasks_badge}
                </Text>
              </Row>,
            )}
        </Row>
      </Column>
    </Button>
  );
}
