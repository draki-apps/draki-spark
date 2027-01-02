import {
  Button,
  batch,
  Column,
  Container,
  Row,
  Spacer,
  Text,
} from '@draki/core';
import { KitButton } from '@draki/gpui-kit';
import { WarningCircleIcon } from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton, onOffToggle } from './bits';
import { CARD, HINT, SEG, SEG_TRACK, TITLE } from './styles';

function presetSegment(shortcut: string) {
  return (
    <Button
      data-active={model.active_hotkey.eq(shortcut)}
      class={SEG}
      onClick={actions.chooseCustomHotkey(shortcut)}
    >
      <Text style={{ fontFamily: geistMono }} class="text-[12px]">
        {shortcut}
      </Text>
    </Button>
  );
}

export function HotkeysPanel() {
  const { t } = useSparkI18n();
  const isWindows = model.hotkey_guidance.contains('Windows');
  const isLinux = model.hotkey_guidance.contains('Linux (');
  const isMacos = isWindows.not().and(isLinux.not());
  const hasRegistrationIssue = model.hotkey_guidance.contains(
    'Registration issue:',
  );

  return (
    <Column class="w-full gap-3.5">
      {hasRegistrationIssue.branch(
        <Container
          data-testid="spark-hotkey-registration-banner"
          class="w-full px-3.5 py-2.5 rounded-xl bg-[#d93025]/12 border border-[#d93025]/28"
        >
          <Row class="w-full gap-2.5 items-center">
            <WarningCircleIcon className="size-4 shrink-0 text-[#c5221f] dark:text-[#f28b82]" />
            <Text
              style={{ fontFamily: geist }}
              class="flex-1 min-w-0 text-[12px] text-[#8c1d18] dark:text-[#f28b82]"
            >
              {model.hotkey_guidance}
            </Text>
          </Row>
        </Container>,
      )}
      {isMacos.and(model.spotlight_conflict).branch(
        <Container class="w-full px-3.5 py-2.5 rounded-xl bg-[#ed8100]/12 border border-[#ed8100]/28">
          <Row class="w-full gap-2.5 items-center">
            <WarningCircleIcon className="size-4 shrink-0 text-[#c46a00] dark:text-[#f5a756]" />
            <Text
              style={{ fontFamily: geist }}
              class="flex-1 min-w-0 text-[12px] text-[#8a4b00] dark:text-[#f5a756]"
            >
              {t('settings.hotkeys.spotlightConflict')}
            </Text>
          </Row>
        </Container>,
      )}
      <Container class={CARD}>
        <Column class="w-full gap-2.5">
          <Row class="w-full gap-2 items-center">
            <Text
              style={{ fontFamily: geist }}
              class={`${TITLE} flex-1 min-w-0 truncate`}
            >
              {t('settings.hotkeys.launcherTitle')}
            </Text>
            {helpButton(
              'spark-hotkeys-help-btn',
              t('settings.nav.help'),
              actions.openHelp('hotkeys'),
            )}
          </Row>
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[13px] text-[#0d0e10] dark:text-[#f2f3f5]"
          >
            {model.active_hotkey}
          </Text>
          <Text style={{ fontFamily: geist }} class={HINT}>
            {model.hotkey_guidance}
          </Text>
          {isMacos.not().branch(
            <Row class="pt-1 items-center">
              <Container class={SEG_TRACK}>
                {isWindows.branch(
                  <Row class="gap-1 items-center">
                    {presetSegment('Alt+Space')}
                    {presetSegment('Ctrl+Space')}
                    {presetSegment('Win+Alt+Space')}
                  </Row>,
                  <Row class="gap-1 items-center">
                    {presetSegment('Alt+Space')}
                    {presetSegment('Ctrl+Space')}
                    {presetSegment('Super+Alt+Space')}
                  </Row>,
                )}
              </Container>
            </Row>,
          )}
        </Column>
      </Container>
      {isMacos.branch(
        <Container class={CARD}>
          <Column class="w-full gap-3">
            <Row class="w-full gap-3 items-center">
              <Column class="flex-1 min-w-0 gap-1">
                <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
                  {t('settings.hotkeys.spotlightTitle')}
                </Text>
                <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                  {t('settings.hotkeys.spotlightHint')}
                </Text>
              </Column>
              {model.spotlight_disabled_by_spark.branch(
                <Text
                  style={{ fontFamily: geist }}
                  class="shrink-0 text-[11px] font-medium text-[#1e8241] dark:text-[#67cc82]"
                >
                  {t('settings.hotkeys.spotlightDisabled')}
                </Text>,
                <Text
                  style={{ fontFamily: geist }}
                  class="shrink-0 text-[11px] font-medium text-[#586065] dark:text-[#a8adb5]"
                >
                  {t('settings.hotkeys.spotlightActive')}
                </Text>,
              )}
            </Row>
            <Row class="w-full gap-2.5 items-center">
              <KitButton
                variant="glass"
                size="sm"
                onClick={actions.openKeyboardSettings}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  {t('settings.hotkeys.keyboardSettings')}
                </Text>
              </KitButton>
              <KitButton
                variant="primary"
                size="sm"
                onClick={actions.disableSpotlightAndBindCmdSpace}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium text-white"
                >
                  {t('settings.hotkeys.useCmdSpace')}
                </Text>
              </KitButton>
              <Spacer />
              <KitButton
                variant="ghost"
                size="sm"
                onClick={actions.restoreSpotlightHotkey}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  {t('settings.hotkeys.restoreSpotlight')}
                </Text>
              </KitButton>
            </Row>
            <Row class="items-center">
              <Container class={SEG_TRACK}>
                <Row class="gap-1 items-center">
                  {presetSegment('Alt+Space')}
                  {presetSegment('Ctrl+Space')}
                  {presetSegment('Cmd+Shift+Space')}
                </Row>
              </Container>
            </Row>
          </Column>
        </Container>,
      )}
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Column class="gap-1">
            <Text style={{ fontFamily: geist }} class={TITLE}>
              {t('settings.hotkeys.pluginsTitle')}
            </Text>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {t('settings.hotkeys.pluginsHint')}
            </Text>
          </Column>
          <Column class="w-full gap-2">
            {model.plugin_hotkeys.each(
              binding => (
                <Container class="w-full px-3 py-2 rounded-lg bg-[#f6f8fa] dark:bg-white/5 border border-[#151618]/6 dark:border-white/8">
                  <Row class="w-full gap-2.5 items-center">
                    <Text
                      style={{ fontFamily: geist }}
                      class={`${TITLE} shrink-0`}
                    >
                      {binding.label}
                    </Text>
                    <Text
                      style={{ fontFamily: geistMono }}
                      class={`${HINT} flex-1 min-w-0 truncate`}
                    >
                      {binding.shortcut} · {binding.trigger}
                    </Text>
                    {onOffToggle(
                      binding.enabled,
                      batch(
                        actions.togglePluginHotkey(binding.plugin_id),
                        actions.chooseCustomHotkey('__sync_plugin_hotkeys__'),
                      ),
                      'spark-hotkey-enabled',
                      'spark-hotkey-disabled',
                    )}
                  </Row>
                </Container>
              ),
              { key: binding => binding.plugin_id },
            )}
          </Column>
        </Column>
      </Container>
    </Column>
  );
}
