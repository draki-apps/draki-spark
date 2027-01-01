import {
  batch,
  Column,
  Container,
  focus,
  Row,
  Spacer,
  Text,
} from '@draki/core';
import { KitButton, KitDialog, KitInput } from '@draki/gpui-kit';
import { WarningCircleIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { CHOICE_BTN, FIELD, HINT } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function LauncherOverlays({ tx }: { tx: Tx }) {
  return (
    <>
      {model.show_snippet_fill.branch(
        <Container class="w-full h-full bg-[#0d0e10]/45 items-center content-center">
          <Container
            data-testid="spark-snippet-fill"
            class="w-[460px] p-4 rounded-2xl bg-[#f8f9fb]/96 dark:bg-[#14161c]/96 border border-[#151618]/10 dark:border-white/12 shadow-2xl"
          >
            <Column class="w-full gap-3">
              <Row class="w-full items-center">
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[14px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {model.snippet_fill_name}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#8b8e95]"
                >
                  Tab / ⇧Tab switch · ↵ copy · Esc cancel
                </Text>
              </Row>
              <Container
                data-testid="spark-snippet-preview"
                class="w-full px-3 py-2 rounded-xl bg-[#f1f4f7]/90 dark:bg-white/6 border border-[#151618]/10 dark:border-white/12"
              >
                <Text
                  data-testid="spark-snippet-preview-text"
                  style={{ fontFamily: geistMono }}
                  class="text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {model.snippet_fill_preview}
                </Text>
              </Container>
              {model.snippet_fill_count.gt(0).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_0}
                  </Text>
                  <KitInput
                    id="spark-snip-0"
                    data-testid="spark-snip-0"
                    value={model.snip_value_0}
                    onChange={actions.setSnip0}
                    onSubmit={actions.runCommand('submit-snippet')}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(1).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_1}
                  </Text>
                  <KitInput
                    id="spark-snip-1"
                    value={model.snip_value_1}
                    onChange={actions.setSnip1}
                    onSubmit={actions.runCommand('submit-snippet')}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(2).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_2}
                  </Text>
                  <KitInput
                    id="spark-snip-2"
                    value={model.snip_value_2}
                    onChange={actions.setSnip2}
                    onSubmit={actions.runCommand('submit-snippet')}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(3).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_3}
                  </Text>
                  <KitInput
                    id="spark-snip-3"
                    value={model.snip_value_3}
                    onChange={actions.setSnip3}
                    onSubmit={actions.runCommand('submit-snippet')}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(4).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_4}
                  </Text>
                  <KitInput
                    id="spark-snip-4"
                    value={model.snip_value_4}
                    onChange={actions.setSnip4}
                    onSubmit={actions.runCommand('submit-snippet')}
                    className={FIELD}
                  />
                </Column>,
              )}
              {model.snippet_fill_count.gt(5).branch(
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
                  >
                    {model.snip_label_5}
                  </Text>
                  <KitInput
                    id="spark-snip-5"
                    value={model.snip_value_5}
                    onChange={actions.setSnip5}
                    onSubmit={actions.runCommand('submit-snippet')}
                    className={FIELD}
                  />
                </Column>,
              )}
            </Column>
          </Container>
        </Container>,
      )}

      {model.show_cheatsheet.branch(
        <Container class="w-full h-full bg-[#0d0e10]/45 items-center content-center">
          <Container
            data-testid="spark-cheatsheet"
            class="w-[460px] p-4 rounded-2xl bg-[#f8f9fb]/96 dark:bg-[#14161c]/96 border border-[#151618]/10 dark:border-white/12 shadow-2xl"
          >
            <Column class="w-full gap-3">
              <Row class="w-full items-center">
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[14px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  Vim / Leap
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#8b8e95]"
                >
                  Shift+/
                </Text>
              </Row>
              <Row class="w-full gap-4 items-start">
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-semibold text-[#b45309] dark:text-[#fbbf24]"
                  >
                    {tx('Normal', '普通模式')}
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    i / Insert
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Jump: 1–9 left list
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Jump: T–N right dir preview · m / ' marks
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Instant: Q–R query toggles
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Instant: A–G footer actions
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Instant: Space control / preview
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Tab / ⇧Tab mode and tool switch
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    ⌘K Action Drawer
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    j k Down / up
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    h l Back / preview
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    0 G First / last
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+f b Page
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+d u Half page
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+o i Jump list
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Space Preview · y Yank
                  </Text>
                </Column>
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-semibold text-[#005cd4] dark:text-[#8ec4ff]"
                  >
                    {tx('Insert', '插入模式')}
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+[ Normal
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+n j Down
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+p k Up
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Ctrl+u Clear query
                  </Text>
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    Esc Normal, then hide
                  </Text>
                </Column>
              </Row>
            </Column>
          </Container>
        </Container>,
      )}

      {/* Dedicated First-Run Hotkey Onboarding Dialog (separate from Settings) */}
      <KitDialog
        open={model.show_onboarding}
        onClose={batch(
          actions.onboardingAction('dismiss'),
          focus('spark-query'),
        )}
        title="Choose your launcher hotkey"
        description={model.hotkey_guidance
          .isEmpty()
          .select(
            'Replace macOS Spotlight (Cmd+Space) or keep Spotlight and bind another shortcut.',
            model.hotkey_guidance,
          )}
        footer={
          <Row class="w-full items-center">
            <KitButton
              data-testid="spark-onboarding-dismiss-btn"
              variant="ghost"
              size="sm"
              onClick={batch(
                actions.onboardingAction('dismiss'),
                focus('spark-query'),
              )}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                Not now
              </Text>
            </KitButton>
            <Spacer />
            <KitButton
              variant="primary"
              size="sm"
              onClick={actions.onboardingAction('spotlight')}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium text-white"
              >
                Replace Spotlight (Cmd+Space)
              </Text>
            </KitButton>
          </Row>
        }
      >
        <Column data-testid="spark-onboarding-dialog" class="w-full gap-3">
          {model.spotlight_conflict.branch(
            <Container class="w-full px-3 py-2 rounded-xl bg-[#ed8100]/12 border border-[#ed8100]/26">
              <Row class="w-full gap-2 items-center">
                <WarningCircleIcon className="size-4 text-[#c46a00] dark:text-[#f5a756]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] text-[#8a4b00] dark:text-[#f5a756]"
                >
                  Cmd+Space currently belongs to Spotlight or Input Sources.
                </Text>
              </Row>
            </Container>,
          )}
          <Column class="w-full gap-2">
            <Text
              style={{ fontFamily: geist }}
              class="text-[12px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
            >
              Or keep Spotlight and use a custom hotkey:
            </Text>
            <Row class="w-full gap-1.5 flex-wrap items-center">
              <KitButton
                variant="glass"
                size="sm"
                data-active={model.active_hotkey.eq('Alt+Space')}
                className={CHOICE_BTN}
                onClick={actions.onboardingAction('hotkey:Alt+Space')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  Alt+Space
                </Text>
              </KitButton>
              <KitButton
                variant="glass"
                size="sm"
                data-active={model.active_hotkey.eq('Ctrl+Space')}
                className={CHOICE_BTN}
                onClick={actions.onboardingAction('hotkey:Ctrl+Space')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  Ctrl+Space
                </Text>
              </KitButton>
              <KitButton
                variant="glass"
                size="sm"
                data-active={model.active_hotkey.eq('Cmd+Shift+Space')}
                className={CHOICE_BTN}
                onClick={actions.onboardingAction('hotkey:Cmd+Shift+Space')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  Cmd+Shift+Space
                </Text>
              </KitButton>
              <KitButton
                variant="ghost"
                size="sm"
                onClick={actions.onboardingAction('keyboard')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  Keyboard Settings
                </Text>
              </KitButton>
            </Row>
          </Column>
        </Column>
      </KitDialog>
    </>
  );
}
