import { Button, Container, Row, Spacer, Text, Tooltip } from '@draki/core';
import {
  ArrowsClockwiseIcon,
  CheckCircleIcon,
  CheckSquareIcon,
  WarningCircleIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { type SparkI18nHandle, useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/notes/.draki/page.gen';
import { INK_SOFT, MUTED, STATUS_SYNC_BTN, SUBTLE } from './styles';

function renderSyncDot() {
  const status = model.sync_status;
  return status.eq('synced').branch(
    <Container
      data-testid="spark-notes-sync-dot"
      class="w-2 h-2 rounded-full bg-[#1e8241] dark:bg-[#4ade80]"
    />,
    status
      .eq('syncing')
      .or(status.eq('pending'))
      .branch(
        <Container
          data-testid="spark-notes-sync-dot"
          class="w-2 h-2 rounded-full bg-[#006cec] dark:bg-[#60a5fa]"
        />,
        status
          .eq('conflict')
          .branch(
            <Container
              data-testid="spark-notes-sync-dot"
              class="w-2 h-2 rounded-full bg-[#d97706] dark:bg-[#fbbf24]"
            />,
            status
              .eq('error')
              .branch(
                <Container
                  data-testid="spark-notes-sync-dot"
                  class="w-2 h-2 rounded-full bg-[#dc2626] dark:bg-[#f87171]"
                />,
                <Container
                  data-testid="spark-notes-sync-dot"
                  class="w-2 h-2 rounded-full bg-[#737982] dark:bg-[#8e94a0]"
                />,
              ),
          ),
      ),
  );
}

function renderSyncIndicator(t: SparkI18nHandle['t']) {
  const status = model.sync_status;
  const label = status.eq('synced').select(
    t('notes.syncSynced'),
    status.eq('syncing').select(
      t('notes.syncSyncing'),
      status.eq('pending').select(
        t('notes.syncQueued'),
        status.eq('conflict').select(
          t('notes.syncConflict', {
            count: model.sync_conflict_count,
          }),
          status.eq('error').select(t('notes.syncError'), t('notes.syncLocal')),
        ),
      ),
    ),
  );

  const badge = model.conflict_notes_count.gt(0).branch(
    <Button
      data-testid="spark-notes-sync-status"
      class="shrink-0 px-1.5 py-0.5 rounded-md bg-[#fff7ed] hover:bg-[#ffedd5] dark:bg-[#f59e0b]/16 dark:hover:bg-[#f59e0b]/24 border border-[#f59e0b]/35"
      onClick={actions.focusFirstConflict}
    >
      <Row class="gap-1.5 items-center">
        {renderSyncDot()}
        <Text
          style={{ fontFamily: geist }}
          class="text-[11px] font-semibold text-[#9a4e00] dark:text-[#fbbf24]"
        >
          {label}
        </Text>
      </Row>
    </Button>,
    <Row
      data-testid="spark-notes-sync-status"
      class="shrink-0 gap-1.5 items-center"
    >
      {renderSyncDot()}
      <Text
        style={{ fontFamily: geist }}
        class={`text-[11px] font-medium ${INK_SOFT}`}
      >
        {label}
      </Text>
    </Row>,
  );

  return model.sync_detail
    .isEmpty()
    .not()
    .branch(<Tooltip content={model.sync_detail}>{badge}</Tooltip>, badge);
}

export function NotesStatusBar() {
  const { t } = useSparkI18n();
  const isSaving = model.save_status.eq('saving');
  const isSaveErr = model.save_status.eq('error');

  return (
    <Container
      data-testid="spark-notes-status-bar"
      class="w-full h-[34px] shrink-0 px-3.5 bg-[#eef1f5]/95 dark:bg-[#0c0e13]/95 border-t border-[#151618]/10 dark:border-white/10"
    >
      <Row class="w-full h-full gap-3 items-center">
        <Row class="shrink-0 gap-2.5 items-center">
          <Text
            data-testid="spark-notes-words"
            style={{ fontFamily: geistMono }}
            class={`text-[10.5px] ${MUTED}`}
          >
            {t('notes.wordsCount', { count: model.word_count })}
          </Text>
          <Text
            data-testid="spark-notes-chars"
            style={{ fontFamily: geistMono }}
            class={`text-[10.5px] ${SUBTLE}`}
          >
            {t('notes.charsCount', { count: model.char_count })}
          </Text>
          {model.total_tasks.gt(0).branch(
            <Container
              data-testid="spark-notes-tasks-progress"
              class="shrink-0 px-1.5 py-0.5 rounded-md bg-[#006cec]/10 dark:bg-[#1e89fd]/18 border border-[#006cec]/22 dark:border-[#5ca9ff]/28"
            >
              <Row class="gap-1 items-center">
                <CheckSquareIcon className="size-3 text-[#005cd4] dark:text-[#66b1ff]" />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] font-medium text-[#005cd4] dark:text-[#8ec4ff]"
                >
                  {t('notes.tasksProgress', {
                    done: model.completed_tasks,
                    total: model.total_tasks,
                  })}
                </Text>
              </Row>
            </Container>,
          )}
        </Row>

        <Spacer />

        {model.status_toast
          .isEmpty()
          .not()
          .branch(
            <Text
              data-testid="spark-notes-toast"
              style={{ fontFamily: geist }}
              class={`truncate text-[11px] font-medium ${INK_SOFT}`}
            >
              {model.status_toast}
            </Text>,
          )}

        <Row class="shrink-0 gap-2.5 items-center">
          <Row data-testid="spark-notes-save-state" class="gap-1 items-center">
            {isSaveErr.branch(
              <WarningCircleIcon className="size-3 text-[#dc2626] dark:text-[#f87171]" />,
              isSaving.branch(
                <ArrowsClockwiseIcon className="size-3 text-[#005cd4] dark:text-[#60a5fa]" />,
                <CheckCircleIcon
                  weight="fill"
                  className="size-3 text-[#1e8241] dark:text-[#4ade80]"
                />,
              ),
            )}
            <Text style={{ fontFamily: geist }} class={`text-[11px] ${MUTED}`}>
              {isSaveErr.select(
                t('notes.saveError'),
                isSaving.select(t('notes.saveSaving'), t('notes.saveSaved')),
              )}
            </Text>
          </Row>

          <Container class="w-px h-3.5 bg-[#151618]/12 dark:bg-white/14" />

          {renderSyncIndicator(t)}

          <Button
            data-testid="spark-notes-sync-now-btn"
            class={STATUS_SYNC_BTN}
            onClick={actions.syncNow}
          >
            <Row class="gap-1 items-center">
              <ArrowsClockwiseIcon className={`size-3 ${INK_SOFT}`} />
              <Text
                style={{ fontFamily: geist }}
                class={`text-[10.5px] font-medium ${INK_SOFT}`}
              >
                {model.sync_configured.select(
                  t('notes.syncNow'),
                  t('notes.configureSync'),
                )}
              </Text>
            </Row>
          </Button>
        </Row>
      </Row>
    </Container>
  );
}
