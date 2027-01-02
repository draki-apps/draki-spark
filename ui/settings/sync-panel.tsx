import { Column, Container, Row, Switch, Text } from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import { CheckCircleIcon } from '@phosphor-icons/react/ssr';
import { geist } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton } from './bits';
import { CARD, FIELD, HINT, TITLE } from './styles';

export function SyncPanel() {
  const { t } = useSparkI18n();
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
                {t('settings.sync.auto')}
              </Text>
              <Text style={{ fontFamily: geist }} class={HINT}>
                {t('settings.sync.autoHint')}
              </Text>
            </Column>
            <Container class="shrink-0">
              <Switch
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
          {model.webdav_last_status
            .isEmpty()
            .not()
            .branch(
              <Text
                data-testid="spark-webdav-status"
                style={{ fontFamily: geist }}
                class={HINT}
              >
                {model.webdav_last_status}
              </Text>,
            )}
          {model.webdav_last_sync
            .isEmpty()
            .not()
            .branch(
              <Text style={{ fontFamily: geist }} class={HINT}>
                {model.webdav_last_sync}
              </Text>,
            )}
        </Column>
      </Container>
    </Column>
  );
}
