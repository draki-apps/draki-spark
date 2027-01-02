import {
  Button,
  batch,
  Column,
  Container,
  focus,
  MouseArea,
  Row,
  ScrollArea,
  Spacer,
  Text,
} from '@draki/core';
import { KitInput } from '@draki/gpui-kit';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { OS_ALT_PREFIX, osCmdOrCtrl } from './rows';
import { KBD_CHIP, KBD_TEXT } from './styles';

export function ActionDrawer() {
  const { t } = useSparkI18n();
  const drawerNormal = model.vim_mode.and(model.action_drawer_normal);
  return model.show_action_drawer.branch(
    <Column class="w-full h-full">
      <Spacer />
      <Row class="w-full px-3 pb-11">
        <Spacer />
        <Container
          data-testid="spark-action-drawer"
          class="w-[336px] p-3 rounded-2xl bg-[#f8f9fb]/96 dark:bg-[#14161c]/96 border border-[#151618]/12 dark:border-white/14 shadow-2xl"
        >
          <Column class="w-full gap-2">
            <Row class="w-full gap-2 items-center">
              <Text
                style={{ fontFamily: geist }}
                class="text-[13px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
              >
                {t('actionDrawer.title')}
              </Text>
              <Spacer />
              {drawerNormal.branch(
                <Container
                  data-testid="spark-drawer-mode"
                  class="shrink-0 px-1.5 py-0.5 rounded-full bg-[#7c3aed]/18 border border-[#f59e0b]/70"
                >
                  <Text
                    style={{ fontFamily: geistMono }}
                    class="text-[9px] font-bold text-[#b45309] dark:text-[#fbbf24]"
                  >
                    NORMAL · j/k · 1-9
                  </Text>
                </Container>,
                <Text
                  style={{ fontFamily: geistMono }}
                  class="shrink-0 text-[10px] text-[#6b707a] dark:text-[#a1a5ae]"
                >
                  {`${osCmdOrCtrl('K')} · Esc`}
                </Text>,
              )}
            </Row>
            <MouseArea
              onClick={batch(
                actions.drawerMode('insert'),
                focus('spark-drawer-query'),
              )}
            >
              <KitInput
                id="spark-drawer-query"
                data-testid="spark-drawer-query"
                style={{ fontFamily: geist }}
                disabled={model.action_drawer_normal}
                placeholder={t('actionDrawer.filterPlaceholder')}
                value={model.action_drawer_query}
                onChange={actions.setActionDrawerQuery}
                className="w-full text-[13px]"
              />
            </MouseArea>
            {model.drawer_actions.isEmpty().branch(
              <Column
                data-testid="spark-drawer-empty"
                class="w-full px-2 py-6 gap-1 items-center"
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium text-[#5a5c60] dark:text-[#97989b]"
                >
                  {model.action_drawer_query
                    .trim()
                    .isEmpty()
                    .select(
                      t('actionDrawer.empty'),
                      t('actionDrawer.noMatches'),
                    )}
                </Text>
              </Column>,
              <Container class="w-full max-h-[320px] overflow-hidden">
                <ScrollArea
                  id="spark-drawer-list"
                  data-testid="spark-drawer-list"
                  scrollToIndex={model.action_drawer_index}
                  class="w-full gap-1"
                >
                  {model.drawer_actions.each(
                    (action, index) => (
                      <Button
                        data-testid="spark-drawer-row"
                        data-active={model.action_drawer_index.eq(index)}
                        class="w-full px-2 py-1.5 rounded-lg data-[active]:bg-[#006cec]/14"
                        onClick={batch(
                          actions.activateDrawerIndex(index),
                          focus('spark-query'),
                        )}
                      >
                        <Row class="w-full gap-2 items-center">
                          {drawerNormal.and(action.hint.isEmpty().not()).branch(
                            <Text
                              style={{ fontFamily: geistMono }}
                              class="w-4 shrink-0 text-[10px] font-bold text-[#b45309] dark:text-[#fbbf24]"
                            >
                              {action.hint}
                            </Text>,
                          )}
                          <Text
                            data-testid="spark-drawer-row-label"
                            style={{ fontFamily: geist }}
                            class="flex-1 min-w-0 truncate text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                          >
                            {action.label}
                          </Text>
                          {action.kind
                            .eq('secondary')
                            .and(action.payload.isEmpty().not())
                            .branch(
                              <Container class={KBD_CHIP}>
                                <Text
                                  data-testid="spark-drawer-row-shortcut"
                                  style={{ fontFamily: geistMono }}
                                  class={KBD_TEXT}
                                >
                                  {action.payload}
                                </Text>
                              </Container>,
                            )}
                          {drawerNormal
                            .not()
                            .and(action.hint.isEmpty().not())
                            .branch(
                              <Container class={KBD_CHIP}>
                                <Text
                                  data-testid="spark-drawer-row-slot"
                                  style={{ fontFamily: geistMono }}
                                  class={KBD_TEXT}
                                >
                                  {OS_ALT_PREFIX}
                                  {action.hint}
                                </Text>
                              </Container>,
                            )}
                        </Row>
                      </Button>
                    ),
                    { key: action => action.entry_id.concat(action.label) },
                  )}
                </ScrollArea>
              </Container>,
            )}
          </Column>
        </Container>
      </Row>
    </Column>,
  );
}
