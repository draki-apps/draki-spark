import { type BoolExpr, Column, Container, Row, Text } from '@draki/core';
import { KitButton } from '@draki/gpui-kit';
import { geist, geistMono } from '../../app/fonts.ts';
import { type SparkI18nHandle, useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton } from './bits';
import { CARD, HINT, TITLE } from './styles';

type StatusExpr = { eq: (value: string) => BoolExpr };

const GRANTED =
  'shrink-0 px-2 py-0.5 rounded-full bg-[#e7f6ec] dark:bg-[#1f8a44]/25';
const DENIED =
  'shrink-0 px-2 py-0.5 rounded-full bg-[#fff4df] dark:bg-[#9a6200]/25';
const MANAGED =
  'shrink-0 px-2 py-0.5 rounded-full bg-[#e6ecf0] dark:bg-white/8';
const UNKNOWN =
  'shrink-0 px-2 py-0.5 rounded-full bg-[#e8eef7] dark:bg-[#2a3b55]/35';
const TAG =
  'px-2 py-0.5 rounded-full bg-[#eef3f7] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10';

export function PermissionsPanel() {
  const i18n = useSparkI18n();
  const { t, pick } = i18n;
  const hasLinuxDiag = model.os_permissions.any(p => p.id.contains('linux-'));
  const hasWindowsDiag = model.os_permissions.any(p =>
    p.id.contains('windows-'),
  );
  const hasMacosPerms = hasLinuxDiag.not().and(hasWindowsDiag.not());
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
            {hasLinuxDiag.branch(
              <Text
                style={{ fontFamily: geist }}
                class={`${TITLE} flex-1 min-w-0 truncate`}
              >
                {t('settings.permissions.linuxTitle')}
              </Text>,
            )}
            {hasWindowsDiag.branch(
              <Text
                style={{ fontFamily: geist }}
                class={`${TITLE} flex-1 min-w-0 truncate`}
              >
                {t('settings.permissions.windowsTitle')}
              </Text>,
            )}
            {hasMacosPerms.branch(
              <Text
                style={{ fontFamily: geist }}
                class={`${TITLE} flex-1 min-w-0 truncate`}
              >
                {t('settings.permissions.systemTitle')}
              </Text>,
            )}
            {helpButton(
              'spark-permissions-help-btn',
              t('settings.nav.help'),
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
                {t('settings.permissions.refresh')}
              </Text>
            </KitButton>
          </Row>
          {hasLinuxDiag.branch(
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.permissions.linuxHint')}
            </Text>,
          )}
          {hasWindowsDiag.branch(
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.permissions.windowsHint')}
            </Text>,
          )}
          {hasMacosPerms.branch(
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.permissions.macosHint')}
            </Text>,
          )}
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
                  {pick({ en: perm.title_en, 'zh-CN': perm.title_zh })}
                </Text>
                {statusPill(perm.status, i18n)}
              </Row>
              <Text style={{ fontFamily: geist }} class={HINT}>
                {pick({
                  en: perm.description_en,
                  'zh-CN': perm.description_zh,
                })}
              </Text>
              <Row class="w-full items-center">
                <Container class={TAG}>
                  <Text style={{ fontFamily: geistMono }} class={HINT}>
                    {pick({ en: perm.features_en, 'zh-CN': perm.features_zh })}
                  </Text>
                </Container>
              </Row>
              {perm.status
                .eq('not_applicable')
                .not()
                .and(perm.id.contains('linux-').not())
                .and(perm.id.contains('windows-').not())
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
                        {t('settings.permissions.grantOpenSettings')}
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
              {t('settings.permissions.pluginTitle')}
            </Text>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.permissions.pluginHint')}
            </Text>
          </Column>
          {capable.isEmpty().branch(
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.permissions.noPluginPermissions')}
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

function statusPill(status: StatusExpr, { t }: SparkI18nHandle) {
  const isDenied = status
    .eq('granted')
    .not()
    .and(status.eq('not_applicable').not())
    .and(status.eq('unknown').not());
  return (
    <Row class="shrink-0 items-center">
      {status.eq('granted').branch(
        <Container class={GRANTED}>
          <Text
            data-testid="spark-permission-status"
            style={{ fontFamily: geist }}
            class="text-[10px] font-semibold text-[#137333] dark:text-[#8ee0aa]"
          >
            {t('settings.permissions.statusGranted')}
          </Text>
        </Container>,
      )}
      {status.eq('not_applicable').branch(
        <Container class={MANAGED}>
          <Text
            data-testid="spark-permission-status"
            style={{ fontFamily: geist }}
            class="text-[10px] font-semibold text-[#5a5c60] dark:text-[#a1a5ae]"
          >
            {t('settings.permissions.statusSystemManaged')}
          </Text>
        </Container>,
      )}
      {status.eq('unknown').branch(
        <Container class={UNKNOWN}>
          <Text
            data-testid="spark-permission-status"
            style={{ fontFamily: geist }}
            class="text-[10px] font-semibold text-[#334e73] dark:text-[#9fc1f0]"
          >
            {t('settings.permissions.statusUnknown')}
          </Text>
        </Container>,
      )}
      {isDenied.branch(
        <Container class={DENIED}>
          <Text
            data-testid="spark-permission-status"
            style={{ fontFamily: geist }}
            class="text-[10px] font-semibold text-[#9a6200] dark:text-[#f5c16c]"
          >
            {t('settings.permissions.statusNotGranted')}
          </Text>
        </Container>,
      )}
    </Row>
  );
}
