import {
  type BoolExpr,
  Button,
  batch,
  Container,
  focus,
  MouseArea,
  Row,
  Text,
  Tooltip,
} from '@draki/core';
import { GlassCapsule, KitButton, KitDivider, KitInput } from '@draki/gpui-kit';
import { Motion, springs } from '@draki/motion';
import { GearSixIcon, XIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { ICON_BTN, INK_ICON, MUTED_ICON } from './styles';
import { TriggerPills } from './trigger-pills';
import { TriggerPillsMore } from './trigger-pills-more';

type Tx = (english: string, chinese: string) => unknown;

export function LauncherQueryBar({
  tx,
  pluginLabel,
  knownTrigger,
}: {
  tx: Tx;
  pluginLabel: unknown;
  knownTrigger: BoolExpr;
}) {
  return (
    <>
      <Container class="w-full px-4 py-3.5 bg-white/32 dark:bg-white/3">
        <Row class="w-full gap-2.5 items-center">
          <Row class="gap-0 items-center">
            <TriggerPills
              tx={tx}
              pluginLabel={pluginLabel}
              knownTrigger={knownTrigger}
            />
            <TriggerPillsMore
              tx={tx}
              pluginLabel={pluginLabel}
              knownTrigger={knownTrigger}
            />
          </Row>

          <Container class="w-full">
            <MouseArea
              onClick={batch(actions.enterInsert, focus('spark-query'))}
            >
              <KitInput
                id="spark-query"
                data-testid="spark-query"
                style={{ fontFamily: geist }}
                disabled={model.vim_normal}
                placeholder={model.trigger_placeholder
                  .isEmpty()
                  .select(
                    'Search apps, files, math, or gg · ddg · gpt · gh · cb · /',
                    model.trigger_placeholder,
                  )}
                value={model.query_input}
                onChange={actions.setQueryInput}
                appearance={false}
                bordered={false}
                className="w-full px-0 py-0 text-[18px] font-normal bg-transparent border-0 rounded-none dark:bg-transparent"
              />
            </MouseArea>
          </Container>

          {model.buffer_count.gt(0).branch(
            <Tooltip content="Show file buffer">
              <Button
                data-testid="spark-buffer-pill"
                class="px-2 py-0.5 rounded-full bg-[#ed8100]/14 border border-[#ed8100]/28"
                onClick={batch(actions.setQuery('buf '), focus('spark-query'))}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#c46a00] dark:text-[#f5a756]"
                >
                  {model.buffer_count} buffered
                </Text>
              </Button>
            </Tooltip>,
          )}

          {model.vim_mode.and(model.vim_normal).branch(
            <Container
              data-testid="spark-vim-mode"
              class="px-2 py-0.5 rounded-full bg-[#7c3aed]/18 border border-[#f59e0b]/70"
            >
              <Text
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-bold text-[#b45309] dark:text-[#fbbf24]"
              >
                NORMAL
              </Text>
            </Container>,
            model.vim_mode.branch(
              <Container
                data-testid="spark-vim-mode"
                class="px-2 py-0.5 rounded-full"
              >
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] font-medium text-[#8b8e95] dark:text-[#6f737b]"
                >
                  INSERT
                </Text>
              </Container>,
            ),
          )}

          {model.searching.branch(
            <GlassCapsule className="px-2.5 py-0.5">
              <Text
                style={{ fontFamily: geist }}
                class="text-[11px] font-medium text-[#005cd4] dark:text-[#8ec4ff]"
              >
                Searching…
              </Text>
            </GlassCapsule>,
          )}

          {model.query
            .isEmpty()
            .not()
            .branch(
              <Motion
                whileHover={{ scale: 1.07 }}
                whileTap={{ scale: 0.92 }}
                transition={springs.snappy}
              >
                {model.trigger_kind.eq('none').branch(
                  <Tooltip content="Clear query">
                    <KitButton
                      data-testid="spark-clear-btn"
                      variant="ghost"
                      size="icon"
                      className={ICON_BTN}
                      onClick={batch(
                        actions.setQuery(''),
                        focus('spark-query'),
                      )}
                    >
                      <XIcon className={`size-3.5 ${MUTED_ICON}`} />
                    </KitButton>
                  </Tooltip>,
                  <Tooltip content="Clear trigger">
                    <KitButton
                      data-testid="spark-clear-trigger-btn"
                      variant="ghost"
                      size="icon"
                      className={ICON_BTN}
                      onClick={batch(
                        actions.clearTrigger,
                        focus('spark-query'),
                      )}
                    >
                      <XIcon className={`size-3.5 ${MUTED_ICON}`} />
                    </KitButton>
                  </Tooltip>,
                )}
              </Motion>,
            )}

          <Motion
            whileHover={{ scale: 1.07 }}
            whileTap={{ scale: 0.92 }}
            transition={springs.snappy}
          >
            <Tooltip content={tx('Settings (⌘,)', '设置 (⌘,)')}>
              <KitButton
                data-testid="spark-settings-btn"
                variant="ghost"
                size="icon"
                className={ICON_BTN}
                onClick={actions.openSettings}
              >
                <GearSixIcon className={`size-4 ${INK_ICON}`} />
              </KitButton>
            </Tooltip>
          </Motion>
        </Row>
      </Container>

      <KitDivider />
    </>
  );
}
