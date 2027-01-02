import { Column, Container, Row, Switch, Text } from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import {
  CheckCircleIcon,
  PencilSimpleIcon,
  WarningCircleIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton } from './bits';
import { CARD, FIELD, HINT, TITLE } from './styles';

const TOGGLE_SYNC_NOTES_ACTION = '__spark_toggle_sync_notes__';

export function SyncPanel() {
  const { t } = useSparkI18n();
  const syncNotesEnabled = model.webdav_last_status
    .contains('Quick Notes: paused')
    .not();
  const hasConflicts = model.webdav_last_sync
    .contains('conflict')
    .or(model.webdav_last_status.contains('conflict'));
  const hasSyncError = model.webdav_last_status.contains('error:');
  const hasNotesSummary = model.webdav_last_sync
    .contains('note')
    .or(model.webdav_last_status.contains('note'));

  return (
    <Column class="w-full gap-3.5">
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Column class="w-full gap-1">
            <Row class="w-full gap-2 items-center">
              <Text
                style={{ fontFamily: geist }}
                class={`${TITLE} flex-1 min-w-0 truncate`}
              >
                {t('settings.sync.cardTitle')}
              </Text>
              <Container class="shrink-0 px-2 py-0.5 rounded-full bg-[#eef2f6] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10">
                <Row class="gap-1 items-center">
                  <PencilSimpleIcon className="size-3 text-[#0059c5] dark:text-[#60a5fa]" />
                  <Text
                    data-testid="spark-webdav-notes-badge"
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                  >
                    {syncNotesEnabled.select(
                      t('settings.sync.notesSyncOn'),
                      t('settings.sync.notesPaused'),
                    )}
                  </Text>
                </Row>
              </Container>
              {helpButton(
                'spark-sync-help-btn',
                t('settings.nav.help'),
                actions.openHelp('sync'),
              )}
            </Row>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.sync.vaultHint')}
            </Text>
          </Column>
          <Column class="w-full gap-1.5">
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.sync.serverUrl')}
            </Text>
            <KitInput
              id="webdav-url"
              data-testid="webdav-url"
              value={model.webdav_server_url}
              onChange={actions.setWebdavServerUrl}
              placeholder={t('settings.sync.urlPlaceholder')}
              className={FIELD}
            />
          </Column>
          <Row class="w-full gap-3">
            <Column class="flex-1 min-w-0 gap-1.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.sync.username')}
              </Text>
              <KitInput
                id="webdav-user"
                data-testid="webdav-user"
                value={model.webdav_username}
                onChange={actions.setWebdavUsername}
                className={FIELD}
              />
            </Column>
            <Column class="flex-1 min-w-0 gap-1.5">
              <Row class="w-full gap-2 items-center">
                <Text
                  style={{ fontFamily: geist }}
                  class={`${HINT} flex-1 min-w-0 truncate`}
                >
                  {t('settings.sync.password')}
                </Text>
                {model.webdav_password_saved.branch(
                  <Row class="shrink-0 gap-1 items-center">
                    <CheckCircleIcon
                      weight="fill"
                      className="size-3.5 text-[#1e8241]"
                    />
                    <Text
                      data-testid="spark-webdav-keychain-status"
                      style={{ fontFamily: geist }}
                      class="text-[11px] text-[#1e8241]"
                    >
                      {t('settings.plugins.savedInKeychain')}
                    </Text>
                  </Row>,
                )}
              </Row>
              <KitInput
                id="webdav-password"
                placeholder="••••••••"
                value={model.webdav_password}
                onChange={actions.setWebdavPassword}
                secure
                className={FIELD}
              />
            </Column>
          </Row>
          <Column class="w-full gap-1.5">
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.sync.remotePath')}
            </Text>
            <KitInput
              id="webdav-path"
              data-testid="webdav-path"
              value={model.webdav_remote_path}
              onChange={actions.setWebdavRemotePath}
              className={FIELD}
            />
          </Column>
          <Row class="w-full gap-4 pt-1 items-center">
            <Column class="flex-1 min-w-0 gap-1">
              <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
                {t('settings.sync.syncNotes')}
              </Text>
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.sync.syncNotesHint')}
              </Text>
            </Column>
            <Container class="shrink-0">
              <Switch
                data-testid="spark-webdav-sync-notes"
                checked={syncNotesEnabled}
                onToggle={actions.setWebdavRemotePath(TOGGLE_SYNC_NOTES_ACTION)}
              />
            </Container>
          </Row>
          <Row class="w-full gap-4 pt-1 items-center">
            <Column class="flex-1 min-w-0 gap-1">
              <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
                {t('settings.sync.auto')}
              </Text>
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.sync.autoHint')}
              </Text>
            </Column>
            <Container class="shrink-0">
              <Switch
                data-testid="spark-webdav-auto-sync"
                checked={model.webdav_auto_sync}
                onToggle={actions.toggleWebdavAutoSync}
              />
            </Container>
          </Row>
          <Row class="w-full gap-4 pt-1 items-center">
            <Column class="flex-1 min-w-0 gap-1">
              <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
                {t('settings.sync.allowInsecureHttp')}
              </Text>
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.sync.allowInsecureHttpHint')}
              </Text>
            </Column>
            <Container class="shrink-0">
              <Switch
                checked={model.webdav_allow_insecure_http}
                onToggle={actions.toggleWebdavAllowInsecureHttp}
              />
            </Container>
          </Row>
          <Row class="w-full gap-2 pt-1 items-center">
            <KitButton
              variant="primary"
              size="sm"
              className="shrink-0"
              onClick={actions.saveWebdav}
            >
              <Text
                data-testid="spark-webdav-save"
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium text-white"
              >
                {t('settings.sync.save')}
              </Text>
            </KitButton>
            <KitButton
              variant="glass"
              size="sm"
              className="shrink-0"
              onClick={actions.testWebdav}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                {t('settings.sync.test')}
              </Text>
            </KitButton>
            <KitButton
              variant="glass"
              size="sm"
              className="shrink-0"
              onClick={actions.pushWebdav}
            >
              <Text
                data-testid="spark-webdav-push"
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                {t('settings.sync.pushNow')}
              </Text>
            </KitButton>
            <KitButton
              variant="glass"
              size="sm"
              className="shrink-0"
              onClick={actions.pullWebdav}
            >
              <Text
                data-testid="spark-webdav-pull"
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                {t('settings.sync.pullRestore')}
              </Text>
            </KitButton>
            <KitButton
              variant="glass"
              size="sm"
              className="shrink-0"
              onClick={actions.clearWebdav}
            >
              <Text
                data-testid="spark-webdav-clear"
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                {t('settings.sync.clearDisconnect')}
              </Text>
            </KitButton>
          </Row>
          {hasConflicts.branch(
            <Container
              data-testid="spark-webdav-conflict-badge"
              class="w-full px-3 py-2 rounded-lg bg-[#fff7ed] dark:bg-[#f59e0b]/12 border border-[#f59e0b]/30"
            >
              <Row class="w-full gap-2 items-center">
                <WarningCircleIcon className="size-3.5 shrink-0 text-[#c46a00] dark:text-[#f5a756]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="flex-1 min-w-0 text-[11px] font-medium text-[#8a4b00] dark:text-[#f5a756]"
                >
                  {t('settings.sync.conflictNotice')}
                </Text>
              </Row>
            </Container>,
          )}
          {model.webdav_last_status
            .isEmpty()
            .not()
            .branch(
              <Row class="w-full gap-1.5 items-center">
                {hasSyncError.branch(
                  <WarningCircleIcon className="size-3.5 shrink-0 text-[#c46a00] dark:text-[#f5a756]" />,
                  <CheckCircleIcon
                    weight="fill"
                    className="size-3.5 shrink-0 text-[#1e8241]"
                  />,
                )}
                <Text
                  data-testid="spark-webdav-status"
                  style={{ fontFamily: geist }}
                  class={`${HINT} flex-1 min-w-0`}
                >
                  {model.webdav_last_status}
                </Text>
              </Row>,
            )}
          {model.webdav_last_sync
            .isEmpty()
            .not()
            .branch(
              <Row class="w-full gap-2 items-center">
                <Text
                  data-testid="spark-webdav-last-sync"
                  style={{ fontFamily: geistMono }}
                  class={HINT}
                >
                  {model.webdav_last_sync}
                </Text>
                {hasNotesSummary.branch(
                  <Container class="shrink-0 px-2 py-0.5 rounded-full bg-[#e6f4ea] dark:bg-[#1e8241]/20">
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[10px] font-medium text-[#1e8241] dark:text-[#6ee7b7]"
                    >
                      {t('settings.sync.etagProtected')}
                    </Text>
                  </Container>,
                )}
              </Row>,
            )}
        </Column>
      </Container>
    </Column>
  );
}
