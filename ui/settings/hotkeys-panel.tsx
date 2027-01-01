import { Button, Column, Container, Row, Spacer, Text } from '@draki/core';
import { KitButton } from '@draki/gpui-kit';
import { WarningCircleIcon } from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton, onOffToggle } from './bits';
import { CARD, HINT, SEG, SEG_TRACK, TITLE } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function HotkeysPanel({ tx }: { tx: Tx }) {
  return (
    <Column class="w-full gap-3.5">
      {model.spotlight_conflict.branch(
        <Container class="w-full px-3.5 py-2.5 rounded-xl bg-[#ed8100]/12 border border-[#ed8100]/28">
          <Row class="w-full gap-2.5 items-center">
            <WarningCircleIcon className="size-4 shrink-0 text-[#c46a00] dark:text-[#f5a756]" />
            <Text
              style={{ fontFamily: geist }}
              class="flex-1 min-w-0 text-[12px] text-[#8a4b00] dark:text-[#f5a756]"
            >
              {tx(
                'Cmd+Space still belongs to macOS Spotlight or Input Sources.',
                'Cmd+Space 仍属于 macOS 聚焦或输入法。',
              )}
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
              {tx('Launcher Shortcut', '启动器快捷键')}
            </Text>
            {helpButton(
              'spark-hotkeys-help-btn',
              tx('Help', '帮助'),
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
        </Column>
      </Container>
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Row class="w-full gap-3 items-center">
            <Column class="flex-1 min-w-0 gap-1">
              <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
                {tx('Replace macOS Spotlight', '替换 macOS 聚焦')}
              </Text>
              <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                {tx(
                  'Bind Spark directly to Cmd+Space',
                  '把 Spark 直接绑定到 Cmd+Space',
                )}
              </Text>
            </Column>
            {model.spotlight_disabled_by_spark.branch(
              <Text
                style={{ fontFamily: geist }}
                class="shrink-0 text-[11px] font-medium text-[#1e8241] dark:text-[#67cc82]"
              >
                {tx('Spotlight disabled', '聚焦已停用')}
              </Text>,
              <Text
                style={{ fontFamily: geist }}
                class="shrink-0 text-[11px] font-medium text-[#586065]"
              >
                {tx('Spotlight active', '聚焦仍启用')}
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
                {tx('Keyboard Settings', '键盘设置')}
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
                {tx('Use Cmd+Space', '使用 Cmd+Space')}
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
                {tx('Restore Spotlight', '恢复聚焦')}
              </Text>
            </KitButton>
          </Row>
          <Row class="items-center">
            <Container class={SEG_TRACK}>
              <Row class="gap-1 items-center">
                <Button
                  data-active={model.active_hotkey.eq('Alt+Space')}
                  class={SEG}
                  onClick={actions.chooseCustomHotkey('Alt+Space')}
                >
                  <Text style={{ fontFamily: geistMono }} class="text-[12px]">
                    Alt+Space
                  </Text>
                </Button>
                <Button
                  data-active={model.active_hotkey.eq('Ctrl+Space')}
                  class={SEG}
                  onClick={actions.chooseCustomHotkey('Ctrl+Space')}
                >
                  <Text style={{ fontFamily: geistMono }} class="text-[12px]">
                    Ctrl+Space
                  </Text>
                </Button>
                <Button
                  data-active={model.active_hotkey.eq('Cmd+Shift+Space')}
                  class={SEG}
                  onClick={actions.chooseCustomHotkey('Cmd+Shift+Space')}
                >
                  <Text style={{ fontFamily: geistMono }} class="text-[12px]">
                    Cmd+Shift+Space
                  </Text>
                </Button>
              </Row>
            </Container>
          </Row>
        </Column>
      </Container>
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Column class="gap-1">
            <Text style={{ fontFamily: geist }} class={TITLE}>
              {tx('Plugin Hotkeys', '插件快捷键')}
            </Text>
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx(
                'Jump directly into a trigger from anywhere',
                '从任意位置直接进入某个触发器',
              )}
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
                      actions.togglePluginHotkey(binding.plugin_id),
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
