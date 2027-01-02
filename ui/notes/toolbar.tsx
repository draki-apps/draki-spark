import {
  Button,
  Container,
  Row,
  Show,
  Spacer,
  Text,
  Tooltip,
} from '@draki/core';
import { KitInput } from '@draki/gpui-kit';
import {
  CalendarBlankIcon,
  ColumnsIcon,
  CopyIcon,
  EyeIcon,
  PencilSimpleIcon,
  PushPinIcon,
  PushPinSimpleIcon,
  PushPinSlashIcon,
  SidebarSimpleIcon,
  TrashIcon,
  WarningCircleIcon,
  XIcon,
} from '@phosphor-icons/react/ssr';
import { geist } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/notes/.draki/page.gen';
import {
  ACCENT,
  ICON_ACTION_BTN,
  INK,
  INK_SOFT,
  MODE_SEG,
  MODE_TRACK,
  MUTED,
  notesCmd,
  notesCmdShift,
} from './styles';

export function NotesToolbar() {
  const { t } = useSparkI18n();
  const hasActiveNote = model.active_note_id.isEmpty().not();
  const isEditMode = model.view_mode.eq('edit');
  const isSplitMode = model.view_mode.eq('split');
  const isPreviewMode = model.view_mode.eq('preview');

  return (
    <Container
      windowDrag
      data-testid="spark-notes-toolbar"
      class="w-full h-[50px] shrink-0 px-3.5 bg-white/45 dark:bg-[#101319]/75 border-b border-[#151618]/10 dark:border-white/10"
    >
      <Row class="w-full h-full gap-2 items-center">
        <Tooltip
          content={t('notes.toggleSidebarTooltip', {
            shortcut: notesCmd('\\'),
          })}
        >
          <Button
            data-testid="spark-notes-sidebar-toggle"
            aria-label={t('notes.toggleSidebarTooltip', {
              shortcut: notesCmd('\\'),
            })}
            data-active={model.sidebar_collapsed.not()}
            class={ICON_ACTION_BTN}
            onClick={actions.toggleSidebar}
          >
            <Container class="w-full h-full items-center content-center">
              <SidebarSimpleIcon className={`size-4 ${INK_SOFT}`} />
            </Container>
          </Button>
        </Tooltip>

        <Show when={hasActiveNote}>
          <Row class="flex-1 min-w-0 gap-2 items-center">
            {model.active_note_daily.branch(
              <Container class="shrink-0 px-2 py-0.5 rounded-md bg-[#006cec]/12 dark:bg-[#1e89fd]/20 border border-[#006cec]/25 dark:border-[#5ca9ff]/32">
                <Row class="gap-1 items-center">
                  <CalendarBlankIcon className={`size-3 ${ACCENT}`} />
                  <Text
                    style={{ fontFamily: geist }}
                    class={`text-[10.5px] font-semibold ${ACCENT}`}
                  >
                    {t('notes.dailyBadge')}
                  </Text>
                </Row>
              </Container>,
            )}
            {model.active_note_conflict.branch(
              <Container
                data-testid="spark-notes-header-conflict"
                class="shrink-0 px-2 py-0.5 rounded-md bg-[#fff7ed] dark:bg-[#f59e0b]/18 border border-[#f59e0b]/38"
              >
                <Row class="gap-1 items-center">
                  <WarningCircleIcon className="size-3 text-[#c46a00] dark:text-[#fbbf24]" />
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[10.5px] font-semibold text-[#9a4e00] dark:text-[#fbbf24]"
                  >
                    {t('notes.conflictBadge')}
                  </Text>
                </Row>
              </Container>,
            )}
            <KitInput
              id="spark-notes-title"
              data-testid="spark-notes-title"
              value={model.editor_title}
              onChange={actions.onTitleChange}
              placeholder={t('notes.titlePlaceholder')}
              appearance={false}
              bordered={false}
              className={`flex-1 min-w-0 text-[14.5px] font-semibold ${INK}`}
            />
          </Row>
        </Show>

        <Show when={hasActiveNote.not()}>
          <Row class="flex-1 min-w-0 items-center">
            <Text
              style={{ fontFamily: geist }}
              class={`truncate text-[14px] font-semibold ${INK}`}
            >
              {t('notes.windowTitle')}
            </Text>
          </Row>
        </Show>

        <Show when={hasActiveNote}>
          <Tooltip
            content={t('notes.toggleModeTooltip', {
              shortcut: notesCmd('E'),
            })}
          >
            <Container
              data-testid="spark-notes-mode-switcher"
              class={MODE_TRACK}
            >
              <Row class="gap-0.5 items-center">
                <Button
                  data-testid="spark-notes-mode-edit"
                  data-active={isEditMode}
                  class={MODE_SEG}
                  onClick={actions.setViewMode('edit')}
                >
                  {isEditMode.branch(
                    <Row class="gap-1 items-center">
                      <PencilSimpleIcon className={`size-3.5 ${ACCENT}`} />
                      <Text
                        style={{ fontFamily: geist }}
                        class={`text-[11px] font-semibold ${INK}`}
                      >
                        {t('notes.modeEdit')}
                      </Text>
                    </Row>,
                    <Row class="gap-1 items-center">
                      <PencilSimpleIcon className={`size-3.5 ${MUTED}`} />
                      <Text
                        style={{ fontFamily: geist }}
                        class={`text-[11px] font-medium ${MUTED}`}
                      >
                        {t('notes.modeEdit')}
                      </Text>
                    </Row>,
                  )}
                </Button>

                <Button
                  data-testid="spark-notes-mode-split"
                  data-active={isSplitMode}
                  class={MODE_SEG}
                  onClick={actions.setViewMode('split')}
                >
                  {isSplitMode.branch(
                    <Row class="gap-1 items-center">
                      <ColumnsIcon className={`size-3.5 ${ACCENT}`} />
                      <Text
                        style={{ fontFamily: geist }}
                        class={`text-[11px] font-semibold ${INK}`}
                      >
                        {t('notes.modeSplit')}
                      </Text>
                    </Row>,
                    <Row class="gap-1 items-center">
                      <ColumnsIcon className={`size-3.5 ${MUTED}`} />
                      <Text
                        style={{ fontFamily: geist }}
                        class={`text-[11px] font-medium ${MUTED}`}
                      >
                        {t('notes.modeSplit')}
                      </Text>
                    </Row>,
                  )}
                </Button>

                <Button
                  data-testid="spark-notes-mode-preview"
                  data-active={isPreviewMode}
                  class={MODE_SEG}
                  onClick={actions.setViewMode('preview')}
                >
                  {isPreviewMode.branch(
                    <Row class="gap-1 items-center">
                      <EyeIcon className={`size-3.5 ${ACCENT}`} />
                      <Text
                        style={{ fontFamily: geist }}
                        class={`text-[11px] font-semibold ${INK}`}
                      >
                        {t('notes.modePreview')}
                      </Text>
                    </Row>,
                    <Row class="gap-1 items-center">
                      <EyeIcon className={`size-3.5 ${MUTED}`} />
                      <Text
                        style={{ fontFamily: geist }}
                        class={`text-[11px] font-medium ${MUTED}`}
                      >
                        {t('notes.modePreview')}
                      </Text>
                    </Row>,
                  )}
                </Button>
              </Row>
            </Container>
          </Tooltip>
        </Show>

        <Show when={hasActiveNote.not()}>
          <Spacer />
        </Show>

        <Show when={hasActiveNote}>
          <Tooltip
            content={model.active_note_pinned.select(
              t('notes.unpinTooltip', { shortcut: notesCmdShift('P') }),
              t('notes.pinTooltip', { shortcut: notesCmdShift('P') }),
            )}
          >
            <Button
              data-testid="spark-notes-pin-btn"
              aria-label={t('notes.pinTooltip', {
                shortcut: notesCmdShift('P'),
              })}
              data-active={model.active_note_pinned}
              class={ICON_ACTION_BTN}
              onClick={actions.togglePinActive}
            >
              <Container class="w-full h-full items-center content-center">
                {model.active_note_pinned.branch(
                  <PushPinIcon weight="fill" className={`size-4 ${ACCENT}`} />,
                  <PushPinSlashIcon className={`size-4 ${MUTED}`} />,
                )}
              </Container>
            </Button>
          </Tooltip>

          <Tooltip content={t('notes.copyTooltip')}>
            <Button
              data-testid="spark-notes-copy-btn"
              aria-label={t('notes.copyTooltip')}
              class={ICON_ACTION_BTN}
              onClick={actions.copyMarkdown}
            >
              <Container class="w-full h-full items-center content-center">
                <CopyIcon className={`size-4 ${INK_SOFT}`} />
              </Container>
            </Button>
          </Tooltip>

          <Tooltip content={t('notes.deleteTooltip')}>
            <Button
              data-testid="spark-notes-delete-btn"
              aria-label={t('notes.deleteTooltip')}
              class={ICON_ACTION_BTN}
              onClick={actions.requestDelete}
            >
              <Container class="w-full h-full items-center content-center">
                <TrashIcon className="size-4 text-[#b43c39] dark:text-[#f87171]" />
              </Container>
            </Button>
          </Tooltip>
        </Show>

        <Tooltip content={t('notes.floatOnTopTooltip')}>
          <Button
            data-testid="spark-notes-float-toggle"
            aria-label={t('notes.floatOnTopTooltip')}
            data-active={model.always_on_top}
            class={ICON_ACTION_BTN}
            onClick={actions.toggleAlwaysOnTop}
          >
            <Container class="w-full h-full items-center content-center">
              {model.always_on_top.branch(
                <PushPinSimpleIcon
                  weight="fill"
                  className={`size-3.5 ${ACCENT}`}
                />,
                <PushPinSimpleIcon className={`size-3.5 ${MUTED}`} />,
              )}
            </Container>
          </Button>
        </Tooltip>

        <Tooltip content={t('notes.closeTooltip')}>
          <Button
            data-testid="spark-notes-close-btn"
            aria-label={t('notes.closeTooltip')}
            class="w-7 h-7 shrink-0 rounded-full bg-[#e5ebf0] hover:bg-[#dae2e9] dark:bg-white/9 dark:hover:bg-white/15"
            onClick={actions.closeNotes}
          >
            <Container class="w-full h-full items-center content-center">
              <XIcon className={`size-3.5 ${INK_SOFT}`} />
            </Container>
          </Button>
        </Tooltip>
      </Row>
    </Container>
  );
}
