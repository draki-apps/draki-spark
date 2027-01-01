import { type BoolExpr, Column, Container, Row, Text } from '@draki/core';
import { KitButton } from '@draki/gpui-kit';
import { geist, geistMono } from '../../app/fonts.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton } from './bits';
import { CARD, HINT, TITLE } from './styles';

type Tx = (english: string, chinese: string) => unknown;
type StatusExpr = { eq: (value: string) => BoolExpr };

const GRANTED =
  'shrink-0 px-2 py-0.5 rounded-full bg-[#e7f6ec] dark:bg-[#1f8a44]/25';
const DENIED =
  'shrink-0 px-2 py-0.5 rounded-full bg-[#fff4df] dark:bg-[#9a6200]/25';
const MANAGED =
  'shrink-0 px-2 py-0.5 rounded-full bg-[#e6ecf0] dark:bg-white/8';
const TAG =
  'px-2 py-0.5 rounded-full bg-[#eef3f7] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10';

export function PermissionsPanel({ tx }: { tx: Tx }) {
  const zh = model.effective_locale.eq('zh-CN');
  const capable = model.plugins.filter(plugin =>
    plugin.enabled
      .and(plugin.category.toLower().eq('wasm'))
      .and(plugin.permissions.isEmpty().not())
      .and(plugin.permissions.eq('No host permissions').not())
      .and(plugin.permissions.eq('Built-in').not()),
  );
  return (
    <Column class="w-full gap-3.5">
      <Container class={CARD}>
        <Column class="w-full gap-1.5">
          <Row class="w-full gap-2 items-center">
            <Text
              style={{ fontFamily: geist }}
              class={`${TITLE} flex-1 min-w-0 truncate`}
            >
              {tx('System Permissions', '系统权限')}
            </Text>
            {helpButton(
              'spark-permissions-help-btn',
              tx('Help', '帮助'),
              actions.openHelp('permissions'),
            )}
            <KitButton
              variant="glass"
              size="sm"
              className="shrink-0"
              onClick={actions.refreshPermissions}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                {tx('Refresh', '刷新状态')}
              </Text>
            </KitButton>
          </Row>
          <Text style={{ fontFamily: geist }} class={HINT}>
            {tx(
              'Window tiling (wm), the switcher (win), and menu search (menu) need Accessibility on macOS.',
              '窗口平铺（wm）、窗口切换（win）和菜单搜索（menu）在 macOS 上需要辅助功能权限。',
            )}
          </Text>
        </Column>
      </Container>
      {model.os_permissions.each(
        perm => (
          <Container class={CARD}>
            <Column class="w-full gap-2">
              <Row class="w-full gap-2 items-center">
                <Text
                  data-testid="spark-permission-title"
                  style={{ fontFamily: geist }}
                  class={`${TITLE} flex-1 min-w-0 truncate`}
                >
                  {zh.select(perm.title_zh, perm.title_en)}
                </Text>
                {statusPill(perm.status, tx)}
              </Row>
              <Text style={{ fontFamily: geist }} class={HINT}>
                {zh.select(perm.description_zh, perm.description_en)}
              </Text>
              <Row class="w-full items-center">
                <Container class={TAG}>
                  <Text style={{ fontFamily: geistMono }} class={HINT}>
                    {zh.select(perm.features_zh, perm.features_en)}
                  </Text>
                </Container>
              </Row>
              {perm.status
                .eq('not_applicable')
                .not()
                .branch(
                  <Row class="w-full pt-0.5 items-center">
                    <KitButton
                      variant="primary"
                      size="sm"
                      onClick={actions.requestOsPermission(perm.id)}
                    >
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[12px] font-medium text-white"
                      >
                        {tx('Grant / Open Settings', '授权 / 前往设置')}
                      </Text>
                    </KitButton>
                  </Row>,
                )}
            </Column>
          </Container>
        ),
        { key: perm => perm.id },
      )}
      <Container class={CARD}>
        <Column class="w-full gap-2.5">
          <Column class="gap-1">
            <Text style={{ fontFamily: geist }} class={TITLE}>
              {tx('Plugin Capability Permissions', '插件能力权限')}
            </Text>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx(
                'Plugins are default-deny. Badges are the only host access an enabled plugin may use. Turn them off in the Plugins tab.',
                '插件默认拒绝所有能力。徽章是已启用插件唯一可用的宿主权限，可在「插件」页关闭。',
              )}
            </Text>
          </Column>
          {capable.isEmpty().branch(
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx(
                'No enabled plugins declare host permissions.',
                '没有已启用的插件声明宿主权限。',
              )}
            </Text>,
            <Column class="w-full gap-2">
              {capable.each(
                plugin => (
                  <Container class="w-full px-3 py-2 rounded-lg bg-[#f6f8fa] dark:bg-white/6 border border-[#151618]/6 dark:border-white/10">
                    <Column class="w-full gap-1">
                      <Row class="w-full gap-2 items-center">
                        <Text
                          style={{ fontFamily: geist }}
                          class="truncate text-[12px] font-medium"
                        >
                          {plugin.name}
                        </Text>
                        {plugin.trigger
                          .isEmpty()
                          .not()
                          .branch(
                            <Text
                              style={{ fontFamily: geistMono }}
                              class={`${HINT} shrink-0`}
                            >
                              {plugin.trigger}
                            </Text>,
                          )}
                      </Row>
                      <Text
                        style={{ fontFamily: geistMono }}
                        class={`${HINT} truncate`}
                      >
                        {plugin.permissions}
                      </Text>
                    </Column>
                  </Container>
                ),
                { key: plugin => plugin.id },
              )}
            </Column>,
          )}
        </Column>
      </Container>
    </Column>
  );
}

function statusPill(status: StatusExpr, tx: Tx) {
  return status.eq('granted').branch(
    <Container class={GRANTED}>
      <Text
        data-testid="spark-permission-status"
        style={{ fontFamily: geist }}
        class="text-[10px] font-semibold text-[#137333] dark:text-[#8ee0aa]"
      >
        {tx('Granted', '已授权')}
      </Text>
    </Container>,
    status.eq('not_applicable').branch(
      <Container class={MANAGED}>
        <Text
          data-testid="spark-permission-status"
          style={{ fontFamily: geist }}
          class="text-[10px] font-semibold text-[#5a5c60] dark:text-[#a1a5ae]"
        >
          {tx('System Managed', '系统管理')}
        </Text>
      </Container>,
      <Container class={DENIED}>
        <Text
          data-testid="spark-permission-status"
          style={{ fontFamily: geist }}
          class="text-[10px] font-semibold text-[#9a6200] dark:text-[#f5c16c]"
        >
          {tx('Not Granted', '未授权')}
        </Text>
      </Container>,
    ),
  );
}
