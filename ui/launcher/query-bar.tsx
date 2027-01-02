import {
  Button,
  batch,
  Container,
  focus,
  MouseArea,
  Row,
  Stack,
  snapToEnd,
  Text,
  Tooltip,
} from '@draki/core';
import { GlassCapsule, KitButton, KitDivider, KitInput } from '@draki/gpui-kit';
import { Motion, springs } from '@draki/motion';
import { GearSixIcon, XIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { MarksChips } from './marks-chips';
import { ModePills, QueryPathPill, QueryToggles } from './query-chrome';
import { IS_MAC, osCmdOrCtrl } from './rows';
import { ICON_BTN, INK_ICON, MUTED_ICON } from './styles';
import { TriggerPills } from './trigger-pills';

const GHOST_CHIP_SHORTCUT = IS_MAC ? '⌃E' : 'Ctrl+E';

export function LauncherQueryBar() {
  const { t } = useSparkI18n();
  const hasGhost = model.ghost_suffix.isEmpty().not();
  return (
    <>
      <Container class="w-full px-4 py-3.5 bg-white/32 dark:bg-white/3">
        <Row class="w-full gap-2.5 items-center">
          <Row class="shrink-0 gap-1.5 items-center">
            <TriggerPills />
            <QueryPathPill />
          </Row>

          <Container class="flex-1 min-w-0">
            <Stack class="w-full overflow-hidden">
              <MouseArea
                onClick={batch(
                  actions.runCommand('insert'),
                  focus('spark-query'),
                )}
              >
                <KitInput
                  id="spark-query"
                  data-testid="spark-query"
                  style={{ fontFamily: geist }}
                  disabled={model.vim_normal.or(
                    model.mark_mode.isEmpty().not(),
                  )}
                  placeholder={model.trigger_placeholder
                    .isEmpty()
                    .or(
                      model.trigger_placeholder.eq(
                        'Search apps, files, math, or gg · ddg · gpt · gh · cb · /',
                      ),
                    )
                    .select(
                      t('shell.searchPlaceholder'),
                      model.trigger_placeholder,
                    )}
                  value={model.query_input}
                  onChange={actions.setQueryInput}
                  appearance={false}
                  bordered={false}
                  className="w-full px-0 py-0 text-[18px] font-normal bg-transparent border-0 rounded-none dark:bg-transparent"
                />
              </MouseArea>
              {hasGhost.branch(
                <Row
                  data-testid="spark-ghost-preview"
                  class="w-full h-full px-[10px] gap-0 items-center overflow-hidden"
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[14px] leading-[20px] font-normal whitespace-nowrap text-transparent"
                  >
                    {model.query_input}
                  </Text>
                  <Text
                    data-testid="spark-ghost-suffix"
                    style={{ fontFamily: geist }}
                    class="text-[14px] leading-[20px] font-normal whitespace-nowrap text-[#151618]/36 dark:text-[#f2f3f5]/34"
                  >
                    {model.ghost_suffix}
                  </Text>
                </Row>,
              )}
            </Stack>
          </Container>

          <MarksChips />
          {model.mark_mode.eq('set').branch(
            <Container
              data-testid="spark-mark-mode"
              class="shrink-0 px-2 py-0.5 rounded-full bg-[#f59e0b]/18 border border-[#f59e0b]/70"
            >
              <Text
                data-testid="spark-mark-mode-text"
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-bold whitespace-nowrap text-[#b45309] dark:text-[#fbbf24]"
              >
                MARK · a-z
              </Text>
            </Container>,
            model.mark_mode.eq('jump').branch(
              <Container
                data-testid="spark-mark-mode"
                class="shrink-0 px-2 py-0.5 rounded-full bg-[#8b5cf6]/18 border border-[#8b5cf6]/70"
              >
                <Text
                  data-testid="spark-mark-mode-text"
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] font-bold whitespace-nowrap text-[#6d28d9] dark:text-[#c4b5fd]"
                >
                  MARKS · &apos;a-z
                </Text>
              </Container>,
            ),
          )}
          <QueryToggles />
          {model.buffer_count.gt(0).branch(
            <Container class="shrink-0">
              <Tooltip content={t('shell.showFileBuffer')}>
                <Button
                  data-testid="spark-buffer-pill"
                  class="shrink-0 px-2 py-0.5 rounded-full bg-[#ed8100]/14 border border-[#ed8100]/28"
                  onClick={batch(
                    actions.setQuery('buf '),
                    focus('spark-query'),
                  )}
                >
                  <Text
                    data-testid="spark-buffer-pill-text"
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium whitespace-nowrap text-[#c46a00] dark:text-[#f5a756]"
                  >
                    {t('shell.bufferedCount', { count: model.buffer_count })}
                  </Text>
                </Button>
              </Tooltip>
            </Container>,
          )}

          {model.vim_mode.and(model.vim_normal).branch(
            <Container
              data-testid="spark-vim-mode"
              class="shrink-0 px-2 py-0.5 rounded-full bg-[#7c3aed]/18 border border-[#f59e0b]/70"
            >
              <Text
                data-testid="spark-vim-mode-text"
                style={{ fontFamily: geistMono }}
                class="text-[10px] font-bold text-[#b45309] dark:text-[#fbbf24]"
              >
                NORMAL
              </Text>
            </Container>,
            model.vim_mode.branch(
              <Container
                data-testid="spark-vim-mode"
                class="shrink-0 px-2 py-0.5 rounded-full"
              >
                <Text
                  data-testid="spark-vim-mode-text"
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] font-medium text-[#8b8e95] dark:text-[#6f737b]"
                >
                  INSERT
                </Text>
              </Container>,
            ),
          )}

          {model.searching.branch(
            <GlassCapsule className="shrink-0 px-2.5 py-0.5">
              <Text
                data-testid="spark-searching-pill"
                style={{ fontFamily: geist }}
                class="text-[11px] font-medium whitespace-nowrap text-[#005cd4] dark:text-[#8ec4ff]"
              >
                {t('shell.searching')}
              </Text>
            </GlassCapsule>,
            hasGhost.branch(
              <Container class="shrink-0">
                <Tooltip
                  content={t('history.acceptGhostTooltip', {
                    shortcut: GHOST_CHIP_SHORTCUT,
                  })}
                >
                  <Button
                    data-testid="spark-ghost-accept-btn"
                    class="shrink-0 px-1.5 py-0.5 rounded-md border border-[#151618]/10 bg-white/55 hover:bg-white/85 dark:bg-white/6 dark:border-white/10 dark:hover:bg-white/14"
                    onClick={batch(
                      actions.historyAction('accept-full'),
                      focus('spark-query'),
                      snapToEnd('spark-query'),
                    )}
                  >
                    <Text
                      data-testid="spark-ghost-accept-label"
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] font-medium whitespace-nowrap text-[#6f737b] dark:text-[#9ca3af]"
                    >
                      {GHOST_CHIP_SHORTCUT}
                    </Text>
                  </Button>
                </Tooltip>
              </Container>,
            ),
          )}

          {model.query
            .isEmpty()
            .not()
            .branch(
              <Container class="shrink-0">
                <Motion
                  whileHover={{ scale: 1.07 }}
                  whileTap={{ scale: 0.92 }}
                  transition={springs.snappy}
                >
                  {model.trigger_kind.eq('none').branch(
                    <Tooltip content={t('shell.clearQuery')}>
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
                    <Tooltip content={t('shell.clearTrigger')}>
                      <KitButton
                        data-testid="spark-clear-trigger-btn"
                        variant="ghost"
                        size="icon"
                        className={ICON_BTN}
                        onClick={batch(
                          actions.leaveTrigger(true),
                          focus('spark-query'),
                        )}
                      >
                        <XIcon className={`size-3.5 ${MUTED_ICON}`} />
                      </KitButton>
                    </Tooltip>,
                  )}
                </Motion>
              </Container>,
            )}

          <Container class="shrink-0">
            <Motion
              whileHover={{ scale: 1.07 }}
              whileTap={{ scale: 0.92 }}
              transition={springs.snappy}
            >
              <Tooltip
                content={t('shell.settingsTooltip', {
                  shortcut: osCmdOrCtrl(','),
                })}
              >
                <KitButton
                  data-testid="spark-settings-btn"
                  variant="ghost"
                  size="icon"
                  className={ICON_BTN}
                  onClick={actions.runCommand('settings')}
                >
                  <GearSixIcon className={`size-4 ${INK_ICON}`} />
                </KitButton>
              </Tooltip>
            </Motion>
          </Container>
        </Row>
      </Container>

      <ModePills />
      <KitDivider />
    </>
  );
}
