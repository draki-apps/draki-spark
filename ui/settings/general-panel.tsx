import {
  Button,
  batch,
  Column,
  Container,
  Progress,
  Row,
  Switch,
  Text,
} from '@draki/core';
import { KitButton } from '@draki/gpui-kit';
import {
  MonitorIcon,
  MoonIcon,
  SunIcon,
  WarningCircleIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { CARD, HINT, INK, SEG, SEG_TRACK, TITLE } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function GeneralPanel({
  tx,
  theme,
  i18n,
}: {
  tx: Tx;
  theme: { set: (value: string) => unknown };
  i18n: { setLocale: (locale: string) => unknown };
}) {
  return (
    <Column class="w-full gap-3.5">
      <Container class={CARD}>
        <Row class="w-full gap-4 items-center">
          <Column class="flex-1 min-w-0 gap-1">
            <Text
              data-testid="spark-settings-appearance-label"
              style={{ fontFamily: geist }}
              class={`${TITLE} truncate`}
            >
              {tx('Appearance', '外观')}
            </Text>
            <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
              {tx(
                'Match the system or lock a theme',
                '跟随系统，或固定一种主题',
              )}
            </Text>
          </Column>
          <Container class={`${SEG_TRACK} shrink-0`}>
            <Row class="gap-1 items-center">
              <Button
                data-testid="spark-theme-light"
                data-active={model.theme_pref.eq('light')}
                class={SEG}
                onClick={batch(
                  actions.setThemeGlobal('light'),
                  theme.set('light'),
                )}
              >
                <Row class="gap-1.5 items-center">
                  <SunIcon className="size-3.5 text-[#D97706]" />
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[12px] font-medium"
                  >
                    {tx('Light', '浅色')}
                  </Text>
                </Row>
              </Button>
              <Button
                data-testid="spark-theme-dark"
                data-active={model.theme_pref.eq('dark')}
                class={SEG}
                onClick={batch(
                  actions.setThemeGlobal('dark'),
                  theme.set('dark'),
                )}
              >
                <Row class="gap-1.5 items-center">
                  <MoonIcon className="size-3.5 text-[#6d5efc]" />
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[12px] font-medium"
                  >
                    {tx('Dark', '深色')}
                  </Text>
                </Row>
              </Button>
              <Button
                data-testid="spark-theme-system"
                data-active={model.theme_pref.eq('system')}
                class={SEG}
                onClick={batch(
                  actions.setThemeGlobal('system'),
                  theme.set('system'),
                )}
              >
                <Row class="gap-1.5 items-center">
                  <MonitorIcon className={`size-3.5 ${INK}`} />
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[12px] font-medium"
                  >
                    {tx('System', '跟随系统')}
                  </Text>
                </Row>
              </Button>
            </Row>
          </Container>
        </Row>
      </Container>
      <Container class={CARD}>
        <Row class="w-full gap-4 items-center">
          <Column class="flex-1 min-w-0 gap-1">
            <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
              {tx('Language', '语言')}
            </Text>
            <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
              {tx('Choose the language Spark uses', '选择 Spark 使用的语言')}
            </Text>
          </Column>
          <Container class={`${SEG_TRACK} shrink-0`}>
            <Row class="gap-1 items-center">
              <Button
                data-testid="spark-lang-system"
                data-active={model.locale_pref.eq('system')}
                class={SEG}
                onClick={actions.setLocalePref('system')}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  {tx('System', '跟随系统')}
                </Text>
              </Button>
              <Button
                data-testid="spark-lang-en"
                data-active={model.locale_pref.eq('en')}
                class={SEG}
                onClick={batch(
                  actions.setLocalePref('en'),
                  i18n.setLocale('en'),
                )}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  English
                </Text>
              </Button>
              <Button
                data-testid="spark-lang-zh"
                data-active={model.locale_pref.eq('zh-CN')}
                class={SEG}
                onClick={batch(
                  actions.setLocalePref('zh-CN'),
                  i18n.setLocale('zh-CN'),
                )}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  简体中文
                </Text>
              </Button>
            </Row>
          </Container>
        </Row>
      </Container>
      <Container data-testid="spark-autostart-card" class={CARD}>
        <Column class="w-full gap-2">
          <Row class="w-full gap-4 items-center">
            <Column class="flex-1 min-w-0 gap-1">
              <Text
                data-testid="spark-autostart-title"
                style={{ fontFamily: geist }}
                class={`${TITLE} truncate`}
              >
                {tx('Launch at Login', '开机自启')}
              </Text>
              <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                {tx(
                  'Start Spark automatically in the background when you sign in',
                  '登录系统时在后台自动启动 Spark',
                )}
              </Text>
            </Column>
            <Container class="shrink-0">
              <Switch
                data-testid="spark-autostart-switch"
                checked={model.launch_at_login}
                onToggle={actions.toggleLaunchAtLogin}
              />
            </Container>
          </Row>
          {model.autostart_error
            .isEmpty()
            .not()
            .branch(
              <Row class="w-full gap-2 items-center pt-0.5">
                <WarningCircleIcon className="size-3.5 shrink-0 text-[#c46a00] dark:text-[#f5a756]" />
                <Text
                  data-testid="spark-autostart-error"
                  style={{ fontFamily: geist }}
                  class="flex-1 min-w-0 text-[11px] text-[#8a4b00] dark:text-[#f5a756]"
                >
                  {model.autostart_error}
                </Text>
              </Row>,
            )}
        </Column>
      </Container>
      <Container class={CARD}>
        <Row class="w-full gap-4 items-center">
          <Column class="flex-1 min-w-0 gap-1">
            <Text
              data-testid="spark-vim-mode-title"
              style={{ fontFamily: geist }}
              class={`${TITLE} truncate`}
            >
              {tx('Vim / Leap Mode', 'Vim / Leap 模式')}
            </Text>
            <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
              {tx('Drive the launcher from the keyboard', '用键盘驱动启动器')}
            </Text>
          </Column>
          <Container class="shrink-0">
            <Switch
              data-testid="spark-vim-mode-switch"
              checked={model.vim_mode}
              onToggle={actions.toggleVimMode}
            />
          </Container>
        </Row>
      </Container>
      <Container data-testid="spark-updater-card" class={CARD}>
        <Column class="w-full gap-3">
          <Row class="w-full gap-3 items-center">
            <Column class="flex-1 min-w-0 gap-1">
              <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
                {tx('Software Updates', '软件更新')}
              </Text>
              <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                {tx(
                  'Download & verify Spark release',
                  '有新版本时下载并校验 Spark 更新',
                )}
              </Text>
            </Column>
            <Text
              style={{ fontFamily: geistMono }}
              class="shrink-0 text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
            >
              {model.updater_current_version}
            </Text>
          </Row>
          {model.updater_message
            .isEmpty()
            .not()
            .branch(
              <Text style={{ fontFamily: geist }} class={HINT}>
                {model.updater_message}
              </Text>,
            )}
          {model.updater_available_version
            .isEmpty()
            .not()
            .branch(
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
              >
                {model.updater_available_version}
              </Text>,
            )}
          {model.updater_status.eq('downloading').branch(
            <Column class="w-full gap-1.5">
              <Progress
                value={model.updater_progress}
                max={100}
                class="w-full"
              />
              <Text style={{ fontFamily: geistMono }} class={HINT}>
                {model.updater_progress}%
              </Text>
            </Column>,
          )}
          {model.updater_notes
            .isEmpty()
            .not()
            .branch(
              <Text style={{ fontFamily: geist }} class={HINT}>
                {model.updater_notes}
              </Text>,
            )}
          <Row class="w-full gap-2.5 pt-0.5 items-center">
            <KitButton
              data-testid="spark-check-updates-btn"
              variant="glass"
              size="sm"
              onClick={actions.checkForUpdates}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium"
              >
                {tx('Check for Updates', '检查更新')}
              </Text>
            </KitButton>
            {model.updater_status.eq('available').branch(
              <KitButton
                variant="primary"
                size="sm"
                onClick={actions.installUpdate}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium text-white"
                >
                  {tx('Download & Install', '下载并安装')}
                </Text>
              </KitButton>,
            )}
          </Row>
        </Column>
      </Container>
      <Container class={CARD}>
        <Row class="w-full gap-4 items-center">
          <Column class="flex-1 min-w-0 gap-1">
            <Text style={{ fontFamily: geist }} class={`${TITLE} truncate`}>
              {tx('Application Index', '应用索引')}
            </Text>
            <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
              {tx(
                'Rescan installed apps and system preferences',
                '重新扫描已安装应用和系统偏好设置',
              )}
            </Text>
          </Column>
          <KitButton
            variant="glass"
            size="sm"
            className="shrink-0"
            onClick={actions.reloadIndex}
          >
            <Text style={{ fontFamily: geist }} class="text-[12px] font-medium">
              {tx('Reload Index', '重新索引')}
            </Text>
          </KitButton>
        </Row>
      </Container>
    </Column>
  );
}
