import {
  Button,
  batch,
  Column,
  Container,
  focus,
  Row,
  ScrollArea,
  Show,
  Spacer,
  Text,
  Tooltip,
} from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import {
  CalendarCheckIcon,
  MagnifyingGlassIcon,
  NotebookIcon,
  PlusIcon,
  PushPinIcon,
  XIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/notes/.draki/page.gen';
import { renderNoteCard } from './sidebar-row';
import {
  ACCENT,
  INK,
  INK_SOFT,
  MUTED,
  notesCmd,
  PRIMARY_NEW_BTN,
  QUICK_ACTION_BTN,
  SEARCH_FIELD_WRAP,
  SIDEBAR_SHELL,
  SUBTLE,
  TAG_PILL,
} from './styles';

export function NotesSidebar() {
  const { t } = useSparkI18n();
  const hasFilters = model.search_query
    .isEmpty()
    .not()
    .or(model.active_tag.isEmpty().not());
  const allTagsActive = model.active_tag.isEmpty();

  return (
    <Show when={model.sidebar_collapsed.not()}>
      <Container data-testid="spark-notes-sidebar" class={SIDEBAR_SHELL}>
        <Column class="w-full h-full">
          <Container windowDrag class="w-full px-3 pt-3 pb-2 shrink-0">
            <Column class="w-full gap-2.5">
              <Row class="w-full gap-1.5 items-center">
                <NotebookIcon
                  weight="duotone"
                  className={`size-4 shrink-0 ${ACCENT}`}
                />
                <Text
                  style={{ fontFamily: geist }}
                  class={`text-[12.5px] font-semibold ${INK}`}
                >
                  {t('notes.brand')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class={`text-[10.5px] ${SUBTLE}`}
                >
                  {model.total_notes_count}
                </Text>
              </Row>

              <Row class="w-full gap-1.5 items-center">
                <Tooltip
                  content={t('notes.newNoteTooltip', {
                    shortcut: notesCmd('N'),
                  })}
                >
                  <Button
                    data-testid="spark-notes-new-btn"
                    aria-label={t('notes.newNote')}
                    class={PRIMARY_NEW_BTN}
                    onClick={batch(
                      actions.createNote,
                      focus('spark-notes-title'),
                    )}
                  >
                    <Container class="w-full items-center content-center">
                      <Row class="gap-1.5 items-center">
                        <PlusIcon
                          weight="bold"
                          className="size-3.5 text-white"
                        />
                        <Text
                          style={{ fontFamily: geist }}
                          class="truncate text-[11.5px] font-semibold text-white"
                        >
                          {t('notes.newNote')}
                        </Text>
                      </Row>
                    </Container>
                  </Button>
                </Tooltip>

                <Tooltip
                  content={t('notes.todayTooltip', {
                    shortcut: notesCmd('D'),
                  })}
                >
                  <Button
                    data-testid="spark-notes-today-btn"
                    aria-label={t('notes.today')}
                    class={QUICK_ACTION_BTN}
                    onClick={actions.openDailyNote}
                  >
                    <Container class="w-full items-center content-center">
                      <Row class="gap-1.5 items-center">
                        <CalendarCheckIcon className={`size-3.5 ${ACCENT}`} />
                        <Text
                          style={{ fontFamily: geist }}
                          class={`truncate text-[11.5px] font-medium ${INK_SOFT}`}
                        >
                          {t('notes.today')}
                        </Text>
                      </Row>
                    </Container>
                  </Button>
                </Tooltip>
              </Row>

              <Container class={SEARCH_FIELD_WRAP}>
                <Row class="w-full gap-1.5 items-center">
                  <MagnifyingGlassIcon
                    className={`size-3.5 shrink-0 ${MUTED}`}
                  />
                  <KitInput
                    id="spark-notes-search"
                    data-testid="spark-notes-search"
                    value={model.search_query}
                    onChange={actions.setSearchQuery}
                    placeholder={t('notes.filterPlaceholder')}
                    appearance={false}
                    bordered={false}
                    className={`flex-1 min-w-0 text-[12px] ${INK}`}
                  />
                  {hasFilters.branch(
                    <Button
                      data-testid="spark-notes-clear-filter"
                      aria-label={t('notes.clearFilter')}
                      class="w-4 h-4 shrink-0 rounded-full hover:bg-black/8 dark:hover:bg-white/12"
                      onClick={actions.clearFilters}
                    >
                      <Container class="w-full h-full items-center content-center">
                        <XIcon className={`size-3 ${MUTED}`} />
                      </Container>
                    </Button>,
                  )}
                </Row>
              </Container>

              {model.tag_pills
                .isEmpty()
                .not()
                .branch(
                  <Row
                    data-testid="spark-notes-tag-bar"
                    class="w-full gap-1 flex-wrap items-center"
                  >
                    <Button
                      data-testid="spark-notes-tag-all"
                      data-active={allTagsActive}
                      class={TAG_PILL}
                      onClick={actions.clearFilters}
                    >
                      {allTagsActive.branch(
                        <Text
                          style={{ fontFamily: geist }}
                          class={`text-[10.5px] font-semibold ${ACCENT}`}
                        >
                          {t('notes.allTags')}
                        </Text>,
                        <Text
                          style={{ fontFamily: geist }}
                          class={`text-[10.5px] font-medium ${INK_SOFT}`}
                        >
                          {t('notes.allTags')}
                        </Text>,
                      )}
                    </Button>
                    {model.tag_pills.each(
                      pill => (
                        <Button
                          data-testid="spark-notes-tag-pill"
                          data-active={pill.active}
                          class={TAG_PILL}
                          onClick={actions.toggleTagFilter(pill.tag)}
                        >
                          <Row class="gap-1 items-center">
                            {pill.active.branch(
                              <Text
                                style={{ fontFamily: geistMono }}
                                class={`text-[10.5px] font-semibold ${ACCENT}`}
                              >
                                {pill.label}
                              </Text>,
                              <Text
                                style={{ fontFamily: geistMono }}
                                class={`text-[10.5px] font-medium ${INK_SOFT}`}
                              >
                                {pill.label}
                              </Text>,
                            )}
                            <Text
                              style={{ fontFamily: geistMono }}
                              class={`text-[9.5px] ${SUBTLE}`}
                            >
                              {pill.count}
                            </Text>
                          </Row>
                        </Button>
                      ),
                      { key: pill => pill.tag },
                    )}
                  </Row>,
                )}
            </Column>
          </Container>

          <ScrollArea
            id="spark-notes-sidebar-scroll"
            class="w-full flex-1 min-h-0"
          >
            <Column class="w-full px-2.5 pb-3 gap-2.5">
              {model.filtered_notes_count.eq(0).branch(
                <Column
                  data-testid="spark-notes-sidebar-empty"
                  class="w-full px-2 py-6 gap-2 items-center"
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class={`text-[12px] font-medium ${INK_SOFT}`}
                  >
                    {hasFilters.select(
                      t('notes.emptyFilterTitle'),
                      t('notes.emptyVaultTitle'),
                    )}
                  </Text>
                  <Text
                    style={{ fontFamily: geist }}
                    class={`text-[11px] text-center ${MUTED}`}
                  >
                    {hasFilters.select(
                      t('notes.emptyFilterHint'),
                      t('notes.emptyVaultHint'),
                    )}
                  </Text>
                  {hasFilters.branch(
                    <KitButton
                      variant="glass"
                      size="sm"
                      onClick={actions.clearFilters}
                    >
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[11px] font-medium"
                      >
                        {t('notes.clearFilter')}
                      </Text>
                    </KitButton>,
                  )}
                </Column>,
                <Column class="w-full gap-2.5">
                  {model.pinned_notes
                    .isEmpty()
                    .not()
                    .branch(
                      <Column
                        data-testid="spark-notes-pinned-section"
                        class="w-full gap-1"
                      >
                        <Row class="w-full px-1.5 gap-1 items-center">
                          <PushPinIcon
                            weight="fill"
                            className={`size-3 ${SUBTLE}`}
                          />
                          <Text
                            style={{ fontFamily: geist }}
                            class={`text-[10.5px] font-semibold ${SUBTLE}`}
                          >
                            {t('notes.pinnedSection')}
                          </Text>
                        </Row>
                        {model.pinned_notes.each(
                          note => renderNoteCard(note, t),
                          { key: note => note.id },
                        )}
                      </Column>,
                    )}

                  {model.recent_notes
                    .isEmpty()
                    .not()
                    .branch(
                      <Column
                        data-testid="spark-notes-recent-section"
                        class="w-full gap-1"
                      >
                        <Row class="w-full px-1.5 items-center">
                          <Text
                            style={{ fontFamily: geist }}
                            class={`text-[10.5px] font-semibold ${SUBTLE}`}
                          >
                            {t('notes.recentSection')}
                          </Text>
                        </Row>
                        {model.recent_notes.each(
                          note => renderNoteCard(note, t),
                          { key: note => note.id },
                        )}
                      </Column>,
                    )}
                </Column>,
              )}
            </Column>
          </ScrollArea>
        </Column>
      </Container>
    </Show>
  );
}
