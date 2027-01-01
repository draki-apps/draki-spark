import { Column, Container, Row, Switch, Text } from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import { geist } from '../../app/fonts.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton } from './bits';
import { CARD, FIELD, HINT, TITLE } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function SyncPanel({ tx }: { tx: Tx }) {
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
                {tx('WebDAV Config Sync', 'WebDAV 配置同步')}
              </Text>
              {helpButton(
                'spark-sync-help-btn',
                tx('Help', '帮助'),
                actions.openHelp('sync'),
              )}
            </Row>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx(
                'Encrypted totp_vault.enc.json syncs as ciphertext.',
                '加密的 totp_vault.enc.json 会以密文同步。',
              )}
            </Text>
          </Column>
          <Column class="w-full gap-1.5">
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx('Server URL', '服务器 URL')}
            </Text>
            <KitInput
              id="webdav-url"
              data-testid="webdav-url"
              value={model.webdav_server_url}
              onChange={actions.setWebdavServerUrl}
              placeholder="https://dav.example.com/remote.php/dav/files/user/"
              className={FIELD}
            />
          </Column>
          <Row class="w-full gap-3">
            <Column class="flex-1 min-w-0 gap-1.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {tx('Username', '用户名')}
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
              <Text style={{ fontFamily: geist }} class={HINT}>
                {tx('Password', '密码')}
              </Text>
              <KitInput
                id="webdav-password"
                value={model.webdav_password}
                onChange={actions.setWebdavPassword}
                secure
                className={FIELD}
              />
            </Column>
          </Row>
          <Column class="w-full gap-1.5">
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx('Remote Path', '远程路径')}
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
                {tx('Auto-Sync', '自动同步')}
              </Text>
              <Text style={{ fontFamily: geist }} class={HINT}>
                {tx(
                  'Push local changes and pull remote changes in the background',
                  '在后台推送本地更改并拉取远程更改',
                )}
              </Text>
            </Column>
            <Container class="shrink-0">
              <Switch
                checked={model.webdav_auto_sync}
                onToggle={actions.toggleWebdavAutoSync}
              />
            </Container>
          </Row>
          <Row class="w-full gap-2.5 pt-1 items-center">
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
                {tx('Save', '保存')}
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
                {tx('Test Connection', '测试连接')}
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
                {tx('Push Now', '立即推送')}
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
                {tx('Pull & Restore', '拉取并恢复')}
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
