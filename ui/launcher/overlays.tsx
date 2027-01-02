import {
  batch,
  Column,
  Container,
  focus,
  pluginEffect,
  Row,
  Spacer,
  type StrInput,
  Text,
  useShortcut,
} from '@draki/core';
import { KitButton, KitDialog, KitInput } from '@draki/gpui-kit';
import { WarningCircleIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { type SparkI18nKey, useSparkI18n } from '../../app/i18n.ts';
import { CHOICE_BTN, FIELD, HINT } from './styles';

const NORMAL_KEYS: readonly SparkI18nKey[] = [
  'cheatsheet.normalInsert',
  'cheatsheet.normalJumpLeft',
  'cheatsheet.normalJumpRightMarks',
  'cheatsheet.normalQueryToggles',
  'cheatsheet.normalFooterActions',
  'cheatsheet.normalSpaceControl',
  'cheatsheet.normalTabSwitch',
  'cheatsheet.normalActionDrawer',
  'cheatsheet.normalMove',
  'cheatsheet.normalPreview',
  'cheatsheet.normalEnds',
  'cheatsheet.normalPage',
  'cheatsheet.normalHalfPage',
  'cheatsheet.normalJumpList',
  'cheatsheet.normalPreviewYank',
];

const INSERT_KEYS: readonly SparkI18nKey[] = [
  'cheatsheet.insertNormal',
  'cheatsheet.insertDown',
  'cheatsheet.insertUp',
  'cheatsheet.insertClear',
  'cheatsheet.insertEscape',
];

function presetBtn(shortcut: string, label = shortcut) {
  return (
    <KitButton
      variant="glass"
      size="sm"
      data-active={model.active_hotkey.eq(shortcut)}
      className={CHOICE_BTN}
      onClick={batch(
        actions.runCommand(`onboarding:hotkey:${shortcut}`),
        pluginEffect('spark-host', 'sync-hotkeys'),
        focus('spark-query'),
      )}
    >
      <Text style={{ fontFamily: geist }} class="text-[12px] font-medium">
        {label}
      </Text>
    </KitButton>
  );
}

function snipField(
  index: number,
  label: StrInput,
  value: StrInput,
  onChange: (next: string) => unknown,
  withTestId = false,
) {
  const id = `spark-snip-${index}`;
  return model.snippet_fill_count.gt(index).branch(
    <Column class="w-full gap-1">
      <Text
        style={{ fontFamily: geist }}
        class="text-[11px] font-medium text-[#586065] dark:text-[#b4b7be]"
      >
        {label}
      </Text>
      <KitInput
        id={id}
        data-testid={withTestId ? id : undefined}
        value={value}
        onChange={onChange}
        onSubmit={actions.runCommand('submit-snippet')}
        className={FIELD}
      />
    </Column>,
  );
}

export function LauncherOverlays() {
  const { t } = useSparkI18n();
  const isWin = model.hotkey_guidance.contains('Windows');
  const isLinux = model.hotkey_guidance.contains('Linux (');
  const isMac = isWin.not().and(isLinux.not());
  const escActive = model.show_onboarding
    .and(model.show_cheatsheet.not())
    .and(model.show_snippet_fill.not())
    .and(model.show_action_drawer.not())
    .and(model.show_history_overlay.not());
  const dismiss = batch(
    actions.runCommand('onboarding:dismiss'),
    focus('spark-query'),
  );
  useShortcut('Escape', dismiss, { allowInInput: true, when: escActive });
  useShortcut('Ctrl+[', dismiss, { allowInInput: true, when: escActive });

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
                  {t('snippetFill.hint')}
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
              {snipField(
                0,
                model.snip_label_0,
                model.snip_value_0,
                actions.setSnip0,
                true,
              )}
              {snipField(
                1,
                model.snip_label_1,
                model.snip_value_1,
                actions.setSnip1,
              )}
              {snipField(
                2,
                model.snip_label_2,
                model.snip_value_2,
                actions.setSnip2,
              )}
              {snipField(
                3,
                model.snip_label_3,
                model.snip_value_3,
                actions.setSnip3,
              )}
              {snipField(
                4,
                model.snip_label_4,
                model.snip_value_4,
                actions.setSnip4,
              )}
              {snipField(
                5,
                model.snip_label_5,
                model.snip_value_5,
                actions.setSnip5,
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
                  {t('cheatsheet.title')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#8b8e95]"
                >
                  {t('cheatsheet.shortcut')}
                </Text>
              </Row>
              <Row class="w-full gap-4 items-start">
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-semibold text-[#b45309] dark:text-[#fbbf24]"
                  >
                    {t('cheatsheet.normalTitle')}
                  </Text>
                  {NORMAL_KEYS.map(key => (
                    <Text key={key} style={{ fontFamily: geist }} class={HINT}>
                      {t(key)}
                    </Text>
                  ))}
                </Column>
                <Column class="w-full gap-1">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[11px] font-semibold text-[#005cd4] dark:text-[#8ec4ff]"
                  >
                    {t('cheatsheet.insertTitle')}
                  </Text>
                  {INSERT_KEYS.map(key => (
                    <Text key={key} style={{ fontFamily: geist }} class={HINT}>
                      {t(key)}
                    </Text>
                  ))}
                </Column>
              </Row>
            </Column>
          </Container>
        </Container>,
      )}

      <KitDialog
        open={model.show_onboarding}
        onClose={dismiss}
        title={t('onboarding.title')}
        description={model.hotkey_guidance
          .isEmpty()
          .select(t('onboarding.description'), model.hotkey_guidance)}
        footer={
          <Row class="w-full items-center">
            <KitButton
              data-testid="spark-onboarding-dismiss-btn"
              variant="ghost"
              size="sm"
              onClick={dismiss}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                {t('onboarding.notNow')}
              </Text>
            </KitButton>
            <Spacer />
            {isMac.branch(
              <KitButton
                variant="primary"
                size="sm"
                onClick={batch(
                  actions.runCommand('onboarding:spotlight'),
                  pluginEffect('spark-host', 'sync-hotkeys'),
                  focus('spark-query'),
                )}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium text-white"
                >
                  {t('onboarding.replaceSpotlight')}
                </Text>
              </KitButton>,
              <KitButton variant="primary" size="sm" onClick={dismiss}>
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium text-white"
                >
                  Continue with Active Shortcut
                </Text>
              </KitButton>,
            )}
          </Row>
        }
      >
        <Column data-testid="spark-onboarding-dialog" class="w-full gap-3">
          {isMac.and(model.spotlight_conflict).branch(
            <Container class="w-full px-3 py-2 rounded-xl bg-[#ed8100]/12 border border-[#ed8100]/26">
              <Row class="w-full gap-2 items-center">
                <WarningCircleIcon className="size-4 text-[#c46a00] dark:text-[#f5a756]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] text-[#8a4b00] dark:text-[#f5a756]"
                >
                  {t('onboarding.conflict')}
                </Text>
              </Row>
            </Container>,
          )}
          {isLinux.and(model.hotkey_guidance.contains('Wayland')).branch(
            <Container class="w-full px-3 py-2 rounded-xl bg-[#005cd4]/10 border border-[#005cd4]/24">
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] text-[#0b4f9c] dark:text-[#8ec4ff]"
              >
                GNOME Wayland: open Settings → Keyboard → View and Customize
                Shortcuts and bind a custom shortcut to `spark`.
              </Text>
            </Container>,
          )}
          {isMac.branch(
            <Row class="w-full gap-1.5 flex-wrap items-center">
              {presetBtn('Alt+Space', 'Use Alt+Space')}
              {presetBtn('Ctrl+Space')}
              {presetBtn('Cmd+Shift+Space')}
              <KitButton
                variant="ghost"
                size="sm"
                onClick={actions.runCommand('onboarding:keyboard')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  {t('onboarding.keyboardSettings')}
                </Text>
              </KitButton>
            </Row>,
          )}
          {isWin.branch(
            <Row class="w-full gap-1.5 flex-wrap items-center">
              {presetBtn('Alt+Space')}
              {presetBtn('Ctrl+Space')}
              {presetBtn('Win+Alt+Space')}
            </Row>,
          )}
          {isLinux.branch(
            <Row class="w-full gap-1.5 flex-wrap items-center">
              {presetBtn('Alt+Space')}
              {presetBtn('Ctrl+Space')}
              {presetBtn('Super+Alt+Space')}
            </Row>,
          )}
        </Column>
      </KitDialog>
    </>
  );
}
