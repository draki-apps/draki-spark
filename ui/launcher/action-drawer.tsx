import {
  Button,
  batch,
  Column,
  Container,
  focus,
  MouseArea,
  Row,
  Spacer,
  Text,
} from '@draki/core';
import { KitInput } from '@draki/gpui-kit';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';

export function ActionDrawer() {
  const showHints = model.vim_mode.not().or(model.action_drawer_normal);
  return model.show_action_drawer.branch(
    <Column class="w-full h-full">
      <Spacer />
      <Row class="w-full px-3 pb-11">
        <Spacer />
        <Container
          data-testid="spark-action-drawer"
          class="w-[320px] p-3 rounded-2xl bg-[#f8f9fb]/96 dark:bg-[#14161c]/96 border border-[#151618]/12 dark:border-white/14 shadow-2xl"
        >
          <Column class="w-full gap-2">
            <Row class="w-full gap-2 items-center">
              <Text
                style={{ fontFamily: geist }}
                class="text-[13px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
              >
                Actions
              </Text>
              <Spacer />
              {model.vim_mode.and(model.action_drawer_normal).branch(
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
                  class="shrink-0 text-[10px] text-[#8b8e95]"
                >
                  esc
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
                placeholder="Filter actions"
                value={model.action_drawer_query}
                onChange={actions.setActionDrawerQuery}
                className="w-full text-[13px]"
              />
            </MouseArea>
            <Column class="w-full gap-1">
              {model.drawer_actions.each(
                (action, index) => (
                  <Button
                    data-testid="spark-drawer-row"
                    data-active={model.action_drawer_index.eq(index)}
                    class="w-full px-2 py-1.5 rounded-lg data-[active]:bg-[#006cec]/14"
                    onClick={actions.activateDrawerIndex(index)}
                  >
                    <Row class="w-full gap-2 items-center">
                      {showHints.and(action.hint.isEmpty().not()).branch(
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
                    </Row>
                  </Button>
                ),
                { key: action => action.entry_id.concat(action.label) },
              )}
            </Column>
          </Column>
        </Container>
      </Row>
    </Column>,
  );
}
