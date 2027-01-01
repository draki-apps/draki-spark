import { Button, Column, Container, Row, Spacer, Text } from '@draki/core';
import { KitInput } from '@draki/gpui-kit';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';

export function ActionDrawer() {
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
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] text-[#8b8e95]"
              >
                esc
              </Text>
            </Row>
            <KitInput
              id="spark-drawer-query"
              data-testid="spark-drawer-query"
              style={{ fontFamily: geist }}
              placeholder="Filter actions"
              value={model.action_drawer_query}
              onChange={actions.setActionDrawerQuery}
              className="w-full text-[13px]"
            />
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
                      {action.hint
                        .isEmpty()
                        .not()
                        .branch(
                          <Text
                            style={{ fontFamily: geistMono }}
                            class="w-4 text-[10px] font-bold text-[#b45309] dark:text-[#fbbf24]"
                          >
                            {action.hint}
                          </Text>,
                        )}
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[12px] font-medium whitespace-nowrap text-[#0d0e10] dark:text-[#f2f3f5]"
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
