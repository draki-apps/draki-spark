import {
  Button,
  batch,
  Column,
  Container,
  focus,
  Row,
  ScrollArea,
  Show,
  Text,
  TextEditor,
  Tooltip,
} from '@draki/core';
import { GpuiMarkdown } from '@draki/gpui-core';
import { KitButton } from '@draki/gpui-kit';
import {
  CalendarCheckIcon,
  CheckSquareIcon,
  CopyIcon,
  MagnifyingGlassIcon,
  NotePencilIcon,
  PlusIcon,
  SquareIcon,
  TrashIcon,
  WarningCircleIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { type SparkI18nHandle, useSparkI18n } from '../../app/i18n.ts';
import {
  actions,
  model,
  type PreviewBlockDisplayExpr,
} from '../../app/notes/.draki/page.gen';
import { ACCENT, INK, INK_SOFT, MUTED, SUBTLE, TASK_ROW } from './styles';

function renderTaskBody(block: PreviewBlockDisplayExpr) {
  return (
    <Row class="w-full gap-2.5 items-start">
      {block.checked.branch(
        <CheckSquareIcon
          weight="fill"
          className="size-4 shrink-0 text-[#1e8241] dark:text-[#4ade80]"
        />,
        <SquareIcon className={`size-4 shrink-0 ${MUTED}`} />,
      )}
      {block.checked.branch(
        <Text
          style={{ fontFamily: geist }}
          class={`flex-1 min-w-0 text-[13.5px] line-through ${SUBTLE}`}
        >
          {block.text}
        </Text>,
        <Text
          style={{ fontFamily: geist }}
          class={`flex-1 min-w-0 text-[13.5px] ${INK}`}
        >
          {block.text}
        </Text>,
      )}
    </Row>
  );
}

function renderInteractiveTask(block: PreviewBlockDisplayExpr) {
  const inner = block.indent_level
    .eq(0)
    .branch(
      renderTaskBody(block),
      block.indent_level
        .eq(1)
        .branch(
          <Container class="w-full pl-4">{renderTaskBody(block)}</Container>,
          block.indent_level
            .eq(2)
            .branch(
              <Container class="w-full pl-8">
                {renderTaskBody(block)}
              </Container>,
              <Container class="w-full pl-12">
                {renderTaskBody(block)}
              </Container>,
            ),
        ),
    );

  return (
    <Button
      data-testid="spark-notes-task-item"
      data-active={block.checked}
      class={TASK_ROW}
      onClick={actions.toggleChecklistLine(block.line_index)}
    >
      {inner}
    </Button>
  );
}

function renderEditorCanvas(t: SparkI18nHandle['t']) {
  return (
    <Container
      data-testid="spark-notes-editor-pane"
      class="flex-1 min-w-0 h-full px-6 py-4 overflow-hidden bg-white/82 dark:bg-[#13161d]/88"
    >
      <TextEditor
        content={model.editor_content}
        placeholder={t('notes.editorPlaceholder')}
        highlight="md"
        onAction={actions.onEditorChange}
        style={{ fontFamily: geistMono }}
        class="h-full text-[13.5px]"
      />
    </Container>
  );
}

function renderPreviewCanvas(t: SparkI18nHandle['t']) {
  return (
    <Container
      data-testid="spark-notes-preview-pane"
      class="flex-1 min-w-0 h-full overflow-hidden bg-[#fbfcfe]/86 dark:bg-[#0f1218]/88"
    >
      <ScrollArea id="spark-notes-preview-scroll" class="w-full h-full">
        <Column class="w-full px-6 py-4 gap-1.5">
          {model.preview_blocks.isEmpty().branch(
            <Text style={{ fontFamily: geist }} class={`text-[13px] ${SUBTLE}`}>
              {t('notes.emptySnippet')}
            </Text>,
            model.preview_blocks.each(
              block =>
                block.is_task.branch(
                  renderInteractiveTask(block),
                  <Container class="w-full py-0.5">
                    <GpuiMarkdown
                      source={block.markdown}
                      selectable
                      onLinkClick={actions.openMarkdownLink}
                      class={`w-full text-[13.5px] ${INK}`}
                    />
                  </Container>,
                ),
              { key: block => block.key },
            ),
          )}
        </Column>
      </ScrollArea>
    </Container>
  );
}

export function NotesWorkspace() {
  const { t } = useSparkI18n();
  const hasActiveNote = model.active_note_id.isEmpty().not();
  const isFilteredEmpty = model.total_notes_count
    .gt(0)
    .and(
      model.search_query.isEmpty().not().or(model.active_tag.isEmpty().not()),
    );

  return (
    <Column class="w-full flex-1 min-h-0">
      <Show when={hasActiveNote.and(model.active_note_conflict)}>
        <Container
          data-testid="spark-notes-conflict-banner"
          class="w-full shrink-0 px-4 py-2 bg-[#fff7ed] dark:bg-[#f59e0b]/14 border-b border-[#f59e0b]/35"
        >
          <Row class="w-full gap-2 items-center">
            <WarningCircleIcon className="size-3.5 shrink-0 text-[#c46a00] dark:text-[#fbbf24]" />
            <Text
              style={{ fontFamily: geist }}
              class="flex-1 min-w-0 text-[11.5px] font-medium text-[#8a4b00] dark:text-[#fbbf24]"
            >
              {t('notes.conflictBanner')}
            </Text>
            <Tooltip content={t('notes.copyTooltip')}>
              <Button
                aria-label={t('notes.copyTooltip')}
                class="w-6 h-6 shrink-0 rounded-md hover:bg-[#f59e0b]/15 dark:hover:bg-[#fbbf24]/15"
                onClick={actions.copyMarkdown}
              >
                <Container class="w-full h-full items-center content-center">
                  <CopyIcon className="size-3.5 text-[#8a4b00] dark:text-[#fbbf24]" />
                </Container>
              </Button>
            </Tooltip>
            <Tooltip content={t('notes.deleteTooltip')}>
              <Button
                aria-label={t('notes.deleteTooltip')}
                class="w-6 h-6 shrink-0 rounded-md hover:bg-[#f59e0b]/15 dark:hover:bg-[#fbbf24]/15"
                onClick={actions.requestDelete}
              >
                <Container class="w-full h-full items-center content-center">
                  <TrashIcon className="size-3.5 text-[#b43c39] dark:text-[#f87171]" />
                </Container>
              </Button>
            </Tooltip>
          </Row>
        </Container>
      </Show>

      <Show when={hasActiveNote.not()}>
        <Container
          data-testid="spark-notes-empty-workspace"
          class="w-full flex-1 min-h-0 px-8 py-10 items-center content-center bg-white/75 dark:bg-[#11141b]/82"
        >
          {isFilteredEmpty.branch(
            <Column class="max-w-md gap-3 items-center">
              <Container class="w-11 h-11 rounded-2xl items-center content-center bg-[#006cec]/10 dark:bg-[#1e89fd]/18 border border-[#006cec]/22 dark:border-[#5ca9ff]/30">
                <MagnifyingGlassIcon className={`size-5 ${ACCENT}`} />
              </Container>
              <Text
                style={{ fontFamily: geist }}
                class={`text-[15px] font-semibold text-center ${INK}`}
              >
                {t('notes.emptyFilterTitle')}
              </Text>
              <Text
                style={{ fontFamily: geist }}
                class={`text-[12px] text-center ${MUTED}`}
              >
                {t('notes.emptyFilterHint')}
              </Text>
              <Row class="gap-2 pt-1 items-center">
                <KitButton
                  variant="glass"
                  size="sm"
                  onClick={actions.clearFilters}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class={`text-[12px] font-medium ${INK_SOFT}`}
                  >
                    {t('notes.clearFilter')}
                  </Text>
                </KitButton>
                <KitButton
                  variant="primary"
                  size="sm"
                  onClick={batch(
                    actions.createNote,
                    focus('spark-notes-title'),
                  )}
                >
                  <Row class="gap-1.5 items-center">
                    <PlusIcon weight="bold" className="size-3.5 text-white" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[12px] font-medium text-white"
                    >
                      {t('notes.newNote')}
                    </Text>
                  </Row>
                </KitButton>
              </Row>
            </Column>,
            <Column class="max-w-md gap-3 items-center">
              <Container class="w-11 h-11 rounded-2xl items-center content-center bg-[#006cec]/10 dark:bg-[#1e89fd]/18 border border-[#006cec]/22 dark:border-[#5ca9ff]/30">
                <NotePencilIcon
                  weight="duotone"
                  className={`size-6 ${ACCENT}`}
                />
              </Container>
              <Text
                style={{ fontFamily: geist }}
                class={`text-[15px] font-semibold text-center ${INK}`}
              >
                {t('notes.emptyVaultTitle')}
              </Text>
              <Text
                style={{ fontFamily: geist }}
                class={`text-[12px] text-center ${MUTED}`}
              >
                {t('notes.emptyVaultHint')}
              </Text>
              <Row class="gap-2 pt-1 items-center">
                <KitButton
                  variant="primary"
                  size="sm"
                  onClick={batch(
                    actions.createNote,
                    focus('spark-notes-title'),
                  )}
                >
                  <Row class="gap-1.5 items-center">
                    <PlusIcon weight="bold" className="size-3.5 text-white" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[12px] font-medium text-white"
                    >
                      {t('notes.newNote')}
                    </Text>
                  </Row>
                </KitButton>
                <KitButton
                  variant="glass"
                  size="sm"
                  onClick={actions.openDailyNote}
                >
                  <Row class="gap-1.5 items-center">
                    <CalendarCheckIcon className={`size-3.5 ${ACCENT}`} />
                    <Text
                      style={{ fontFamily: geist }}
                      class={`text-[12px] font-medium ${INK_SOFT}`}
                    >
                      {t('notes.today')}
                    </Text>
                  </Row>
                </KitButton>
                <KitButton
                  variant="glass"
                  size="sm"
                  onClick={actions.openScratchpad}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class={`text-[12px] font-medium ${INK_SOFT}`}
                  >
                    {t('notes.scratchpad')}
                  </Text>
                </KitButton>
              </Row>
            </Column>,
          )}
        </Container>
      </Show>

      <Show when={hasActiveNote.and(model.view_mode.eq('edit'))}>
        {renderEditorCanvas(t)}
      </Show>

      <Show when={hasActiveNote.and(model.view_mode.eq('preview'))}>
        {renderPreviewCanvas(t)}
      </Show>

      <Show when={hasActiveNote.and(model.view_mode.eq('split'))}>
        <Row class="w-full flex-1 min-h-0">
          {renderEditorCanvas(t)}
          <Container class="w-px shrink-0 h-full bg-[#151618]/14 dark:bg-white/14" />
          {renderPreviewCanvas(t)}
        </Row>
      </Show>
    </Column>
  );
}
