import {
  type BoolExpr,
  Button,
  batch,
  Column,
  Container,
  type EventHandler,
  focus,
  Progress,
  Row,
  ScrollArea,
  Show,
  Spacer,
  Switch,
  Text,
  TextEditor,
  useShortcut,
  useTheme,
  useUiState,
  useWindowTitle,
} from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import { useI18n } from '@draki/i18n';
import {
  ArrowSquareOutIcon,
  CheckCircleIcon,
  CloudArrowUpIcon,
  CodeIcon,
  KeyboardIcon,
  LightningIcon,
  LinkSimpleIcon,
  MonitorIcon,
  MoonIcon,
  PencilSimpleIcon,
  PlugIcon,
  SlidersHorizontalIcon,
  SunIcon,
  TrashIcon,
  WarningCircleIcon,
  XIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../fonts.ts';
import { SPARK_CATALOG } from '../i18n.ts';
import { actions, model } from './.draki/page.gen';

const SNIPPET_PLACEHOLDER = '$' + '{1:Name}';
const NAV_ITEM =
  'w-full px-2.5 py-1.5 rounded-lg bg-transparent data-[active]:bg-[#d8e2ff] dark:data-[active]:bg-[#1e89fd]/22';
const CARD =
  'w-full p-3.5 rounded-xl bg-white/82 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10';
const SEG =
  'px-2.5 py-1 rounded-md bg-transparent data-[active]:bg-white data-[active]:shadow-sm dark:data-[active]:bg-[#22262e]';
const FIELD =
  'w-full text-[12px] bg-[#f1f4f7]/90 dark:bg-white/6 border border-[#151618]/10 dark:border-white/12 rounded-[10px]';
const HINT = 'text-[11px] text-[#5a5c60] dark:text-[#97989b]';
const TITLE = 'text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]';
const INK = 'text-[#1d2025] dark:text-[#e6e8ee]';
const MUTED = 'text-[#5a5c60] dark:text-[#a1a5ae]';

function onOffToggle(
  checked: BoolExpr,
  onToggle: EventHandler,
  onId: string,
  offId: string,
) {
  const face = (testId: string, label: string, on: boolean) => (
    <Button
      data-testid={testId}
      data-active={checked}
      class={
        on
          ? 'px-2 py-0.5 rounded-full bg-[#27a453] border border-[#1f8a44]'
          : 'px-2 py-0.5 rounded-full bg-[#e2e9ee] border border-[#151618]/10 dark:bg-white/10 dark:border-white/12'
      }
      onClick={onToggle}
    >
      <Text
        style={{ fontFamily: geist }}
        class={
          on
            ? 'text-[11px] font-semibold text-white'
            : 'text-[11px] font-semibold text-[#3f4248] dark:text-[#d5d7dc]'
        }
      >
        {label}
      </Text>
    </Button>
  );
  return checked.branch(face(onId, 'ON', true), face(offId, 'OFF', false));
}

function chip(label: string, onClick: EventHandler) {
  return (
    <Button
      class="px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10"
      onClick={onClick}
    >
      <Text
        style={{ fontFamily: geistMono }}
        class="text-[10px] text-[#586065] dark:text-[#c7cad1]"
      >
        {label}
      </Text>
    </Button>
  );
}

export default function SettingsPage() {
  useWindowTitle('Spark Settings');
  const theme = useTheme();
  const i18n = useI18n(SPARK_CATALOG, {
    defaultLocale: 'en',
    stateName: 'locale',
  });
  const zh = model.effective_locale.eq('zh-CN');
  const tx = (english: string, chinese: string) => zh.select(chinese, english);
  const [settingsTab, setSettingsTab] = useUiState('general', 'settingsTab');
  const [pluginFilter, setPluginFilter] = useUiState('all', 'pluginFilter');
  const [tokenDraft, setTokenDraft] = useUiState('', 'githubToken');

  useShortcut('Escape', actions.closeSettings, { allowInInput: true });
  useShortcut('CmdOrCtrl+W', actions.closeSettings, { allowInInput: true });

  const pluginMatches = (category: {
    toLower: () => { eq: (value: string) => BoolExpr };
  }) =>
    pluginFilter
      .eq('all')
      .or(pluginFilter.eq('core').and(category.toLower().eq('core')))
      .or(pluginFilter.eq('wasm').and(category.toLower().eq('wasm')))
      .or(
        pluginFilter
          .eq('builtin')
          .and(category.toLower().eq('core').not())
          .and(category.toLower().eq('wasm').not()),
      );

  return (
    <Container
      data-testid="spark-settings-overlay"
      class="w-full h-full bg-[#f8f9fb]/96 dark:bg-[#121418]/96"
    >
      <Row class="w-full h-full">
        <Container class="w-[184px] h-full bg-[#f1f4f7] dark:bg-[#0c0f10]">
          <Column class="w-[184px] h-full px-3 py-3">
            <Column class="w-full gap-4">
              <Row class="w-full gap-2.5 px-1.5 items-center">
                <Container class="w-7 h-7 rounded-lg bg-[#0059c5] items-center content-center">
                  <LightningIcon weight="fill" className="size-4 text-white" />
                </Container>
                <Column class="gap-0">
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[13px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
                  >
                    {i18n.t('settings.product')}
                  </Text>
                  <Text
                    data-testid="spark-settings-title"
                    style={{ fontFamily: geist }}
                    class="text-[11px] text-[#586065] dark:text-[#9b9d9f]"
                  >
                    Settings
                  </Text>
                </Column>
              </Row>
              <Column class="w-full gap-0.5">
                <Button
                  data-testid="spark-tab-general"
                  data-active={settingsTab.eq('general')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('general')}
                >
                  <Row class="w-full items-center gap-2">
                    <SlidersHorizontalIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('General', '通用')}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-hotkeys"
                  data-active={settingsTab.eq('hotkeys')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('hotkeys')}
                >
                  <Row class="w-full items-center gap-2">
                    <KeyboardIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Hotkeys', '快捷键')}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-plugins"
                  data-active={settingsTab.eq('plugins')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('plugins')}
                >
                  <Row class="w-full items-center gap-2">
                    <PlugIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Plugins', '插件')}
                    </Text>
                    <Spacer />
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#586065]"
                    >
                      {model.plugin_count}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-snippets"
                  data-active={settingsTab.eq('snippets')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('snippets')}
                >
                  <Row class="w-full items-center gap-2">
                    <CodeIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Snippets', '片段')}
                    </Text>
                    <Spacer />
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#586065]"
                    >
                      {model.snippet_count}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-quicklinks"
                  data-active={settingsTab.eq('quicklinks')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('quicklinks')}
                >
                  <Row class="w-full items-center gap-2">
                    <LinkSimpleIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Quicklinks', '快速链接')}
                    </Text>
                    <Spacer />
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#586065]"
                    >
                      {model.quicklink_count}
                    </Text>
                  </Row>
                </Button>
                <Button
                  data-testid="spark-tab-sync"
                  data-active={settingsTab.eq('sync')}
                  class={NAV_ITEM}
                  onClick={setSettingsTab('sync')}
                >
                  <Row class="w-full items-center gap-2">
                    <CloudArrowUpIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[13px] font-medium"
                    >
                      {tx('Sync', '同步')}
                    </Text>
                  </Row>
                </Button>
              </Column>
            </Column>
            <Spacer />
            <Text
              style={{ fontFamily: geist }}
              class="text-[10px] text-[#586065] dark:text-[#9b9d9f]"
            >
              {tx('Auto-saved · Esc', '已自动保存 · Esc')}
            </Text>
          </Column>
        </Container>
        <Container class="w-px h-full bg-[#aab3b9]/70 dark:bg-white/12" />
        <Column class="w-[575px] h-full">
          <Container class="w-full h-[56px] px-5 border-b border-[#151618]/8 dark:border-white/8">
            <Row class="w-full h-full items-center">
              <Text
                style={{ fontFamily: geist }}
                class="text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
              >
                {settingsTab
                  .eq('general')
                  .select(
                    tx('General', '通用'),
                    settingsTab
                      .eq('hotkeys')
                      .select(
                        tx('Hotkeys', '快捷键'),
                        settingsTab
                          .eq('plugins')
                          .select(
                            tx('Plugins', '插件'),
                            settingsTab
                              .eq('snippets')
                              .select(
                                tx('Snippets', '片段'),
                                settingsTab
                                  .eq('quicklinks')
                                  .select(
                                    tx('Quicklinks', '快速链接'),
                                    tx('Sync', '同步'),
                                  ),
                              ),
                          ),
                      ),
                  )}
              </Text>
              <Spacer />
              <Button
                class="w-7 h-7 rounded-full bg-[#e2e9ee] dark:bg-white/8"
                onClick={actions.closeSettings}
              >
                <XIcon className={`size-3.5 ${INK}`} />
              </Button>
            </Row>
          </Container>
          <ScrollArea class="w-full h-full">
            <Column class="w-full px-5 py-3.5 gap-3">
              <Show when={settingsTab.eq('general')}>
                <Container class={CARD}>
                  <Row class="w-full gap-3 items-center">
                    <Column class="gap-0.5">
                      <Text style={{ fontFamily: geist }} class={TITLE}>
                        {tx('Appearance', '外观')}
                      </Text>
                      <Text style={{ fontFamily: geist }} class={HINT}>
                        {tx(
                          'Match the system or lock a theme',
                          '跟随系统，或固定一种主题',
                        )}
                      </Text>
                    </Column>
                    <Spacer />
                    <Row class="items-center">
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
                  </Row>
                </Container>
                <Container class={CARD}>
                  <Row class="w-full gap-3 items-center">
                    <Column class="gap-0.5">
                      <Text style={{ fontFamily: geist }} class={TITLE}>
                        {tx('Language', '语言')}
                      </Text>
                      <Text style={{ fontFamily: geist }} class={HINT}>
                        {tx(
                          'Choose the language Spark uses',
                          '选择 Spark 使用的语言',
                        )}
                      </Text>
                    </Column>
                    <Spacer />
                    <Row class="items-center">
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
                  </Row>
                </Container>
                <Container class={CARD}>
                  <Row class="w-full gap-3 items-center">
                    <Column class="gap-0.5">
                      <Text style={{ fontFamily: geist }} class={TITLE}>
                        {tx('Vim / Leap Mode', 'Vim / Leap 模式')}
                      </Text>
                      <Text style={{ fontFamily: geist }} class={HINT}>
                        {tx(
                          'Drive the launcher from the keyboard',
                          '用键盘驱动启动器',
                        )}
                      </Text>
                    </Column>
                    <Spacer />
                    <Switch
                      checked={model.vim_mode}
                      onToggle={actions.toggleVimMode}
                    />
                  </Row>
                </Container>
                <Container data-testid="spark-updater-card" class={CARD}>
                  <Column class="w-full gap-2.5">
                    <Row class="w-full items-center">
                      <Column class="gap-0.5">
                        <Text style={{ fontFamily: geist }} class={TITLE}>
                          {tx('Software Updates', '软件更新')}
                        </Text>
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx(
                            'Download & verify Spark release',
                            '有新版本时下载并校验 Spark 更新',
                          )}
                        </Text>
                      </Column>
                      <Spacer />
                      <Text
                        style={{ fontFamily: geistMono }}
                        class="text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                      >
                        {model.updater_current_version}
                      </Text>
                    </Row>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {model.updater_message}
                    </Text>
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
                      <Column class="w-full gap-1">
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
                    <Row class="w-full gap-2 items-center">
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
                  <Row class="w-full items-center">
                    <Column class="gap-0.5">
                      <Text style={{ fontFamily: geist }} class={TITLE}>
                        {tx('Application Index', '应用索引')}
                      </Text>
                      <Text style={{ fontFamily: geist }} class={HINT}>
                        {tx(
                          'Rescan installed apps and system preferences',
                          '重新扫描已安装应用和系统偏好设置',
                        )}
                      </Text>
                    </Column>
                    <Spacer />
                    <KitButton
                      variant="glass"
                      size="sm"
                      onClick={actions.reloadIndex}
                    >
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[12px] font-medium"
                      >
                        {tx('Reload Index', '重新索引')}
                      </Text>
                    </KitButton>
                  </Row>
                </Container>
              </Show>

              <Show when={settingsTab.eq('hotkeys')}>
                {model.spotlight_conflict.branch(
                  <Container class="w-full px-3 py-2 rounded-xl bg-[#ed8100]/12 border border-[#ed8100]/28">
                    <Row class="w-full gap-2 items-center">
                      <WarningCircleIcon className="size-4 text-[#c46a00] dark:text-[#f5a756]" />
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[12px] text-[#8a4b00] dark:text-[#f5a756]"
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
                  <Column class="w-full gap-2">
                    <Text style={{ fontFamily: geist }} class={TITLE}>
                      {tx('Launcher Shortcut', '启动器快捷键')}
                    </Text>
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
                  <Column class="w-full gap-2.5">
                    <Row class="w-full items-center">
                      <Column class="gap-0.5">
                        <Text style={{ fontFamily: geist }} class={TITLE}>
                          {tx('Replace macOS Spotlight', '替换 macOS 聚焦')}
                        </Text>
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx(
                            'Bind Spark directly to Cmd+Space',
                            '把 Spark 直接绑定到 Cmd+Space',
                          )}
                        </Text>
                      </Column>
                      <Spacer />
                      {model.spotlight_disabled_by_spark.branch(
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[11px] font-medium text-[#1e8241] dark:text-[#67cc82]"
                        >
                          {tx('Spotlight disabled', '聚焦已停用')}
                        </Text>,
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[11px] font-medium text-[#586065]"
                        >
                          {tx('Spotlight active', '聚焦仍启用')}
                        </Text>,
                      )}
                    </Row>
                    <Row class="w-full gap-2 items-center">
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
                    <Row class="w-full gap-1.5 items-center">
                      <Button
                        data-active={model.active_hotkey.eq('Alt+Space')}
                        class={SEG}
                        onClick={actions.chooseCustomHotkey('Alt+Space')}
                      >
                        <Text
                          style={{ fontFamily: geistMono }}
                          class="text-[12px]"
                        >
                          Alt+Space
                        </Text>
                      </Button>
                      <Button
                        data-active={model.active_hotkey.eq('Ctrl+Space')}
                        class={SEG}
                        onClick={actions.chooseCustomHotkey('Ctrl+Space')}
                      >
                        <Text
                          style={{ fontFamily: geistMono }}
                          class="text-[12px]"
                        >
                          Ctrl+Space
                        </Text>
                      </Button>
                      <Button
                        data-active={model.active_hotkey.eq('Cmd+Shift+Space')}
                        class={SEG}
                        onClick={actions.chooseCustomHotkey('Cmd+Shift+Space')}
                      >
                        <Text
                          style={{ fontFamily: geistMono }}
                          class="text-[12px]"
                        >
                          Cmd+Shift+Space
                        </Text>
                      </Button>
                    </Row>
                  </Column>
                </Container>
                <Container class={CARD}>
                  <Column class="w-full gap-2">
                    <Text style={{ fontFamily: geist }} class={TITLE}>
                      {tx('Plugin Hotkeys', '插件快捷键')}
                    </Text>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {tx(
                        'Jump directly into a trigger from anywhere',
                        '从任意位置直接进入某个触发器',
                      )}
                    </Text>
                    {model.plugin_hotkeys.each(
                      binding => (
                        <Row class="w-full gap-2 items-center">
                          <Text style={{ fontFamily: geist }} class={TITLE}>
                            {binding.label}
                          </Text>
                          <Text style={{ fontFamily: geistMono }} class={HINT}>
                            {binding.shortcut} · {binding.trigger}
                          </Text>
                          <Spacer />
                          {onOffToggle(
                            binding.enabled,
                            actions.togglePluginHotkey(binding.plugin_id),
                            'spark-hotkey-enabled',
                            'spark-hotkey-disabled',
                          )}
                        </Row>
                      ),
                      { key: binding => binding.plugin_id },
                    )}
                  </Column>
                </Container>
              </Show>

              <Show when={settingsTab.eq('plugins')}>
                <Row class="items-center">
                  <Button
                    data-active={pluginFilter.eq('all')}
                    class={SEG}
                    onClick={setPluginFilter('all')}
                  >
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium"
                    >
                      {tx('All', '全部')}
                    </Text>
                  </Button>
                  <Button
                    data-active={pluginFilter.eq('core')}
                    class={SEG}
                    onClick={setPluginFilter('core')}
                  >
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium"
                    >
                      {tx('Core', '核心')}
                    </Text>
                  </Button>
                  <Button
                    data-active={pluginFilter.eq('builtin')}
                    class={SEG}
                    onClick={setPluginFilter('builtin')}
                  >
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium"
                    >
                      {tx('Built-in', '内置')}
                    </Text>
                  </Button>
                  <Button
                    data-active={pluginFilter.eq('wasm')}
                    class={SEG}
                    onClick={setPluginFilter('wasm')}
                  >
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[11px] font-medium"
                    >
                      WASM
                    </Text>
                  </Button>
                </Row>
                <Container class="w-full rounded-xl overflow-hidden bg-white/82 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
                  {model.plugins
                    .filter(plugin => pluginMatches(plugin.category))
                    .isEmpty()
                    .branch(
                      <Container class="w-full px-3.5 py-3">
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('No plugins in this group', '这个分组里没有插件')}
                        </Text>
                      </Container>,
                      <Column class="w-full">
                        {model.plugins
                          .filter(plugin => pluginMatches(plugin.category))
                          .each(
                            plugin => (
                              <Container class="w-full px-3.5 py-2 border-t border-[#151618]/8 dark:border-white/8">
                                <Row class="w-full gap-2 items-center">
                                  <Column class="w-[420px] gap-0.5 overflow-hidden">
                                    <Row class="gap-2 items-center">
                                      <Text
                                        data-testid="spark-plugin-name"
                                        style={{ fontFamily: geist }}
                                        class={TITLE}
                                      >
                                        {plugin.name}
                                      </Text>
                                      <Text
                                        style={{ fontFamily: geistMono }}
                                        class={HINT}
                                      >
                                        {plugin.trigger}
                                      </Text>
                                    </Row>
                                    <Text
                                      style={{ fontFamily: geist }}
                                      class={HINT}
                                    >
                                      {plugin.description}
                                    </Text>
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class={HINT}
                                    >
                                      {plugin.domains}
                                    </Text>
                                  </Column>
                                  <Spacer />
                                  {onOffToggle(
                                    plugin.enabled,
                                    actions.togglePlugin(plugin.id),
                                    'spark-plugin-enabled',
                                    'spark-plugin-disabled',
                                  )}
                                </Row>
                              </Container>
                            ),
                            { key: plugin => plugin.id },
                          )}
                      </Column>,
                    )}
                </Container>
                <Container class={CARD}>
                  <Column class="w-full gap-2">
                    <Text style={{ fontFamily: geist }} class={TITLE}>
                      {tx('Browser Sources', '浏览器来源')}
                    </Text>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {tx(
                        'Choose which browsers appear in Bookmarks and History',
                        '选择哪些浏览器出现在书签和历史记录中',
                      )}
                    </Text>
                    <Column class="w-full gap-1.5">
                      {model.browser_sources.each(
                        source => (
                          <Container class="w-full px-2.5 py-1.5 rounded-lg bg-white dark:bg-white/6 border border-[#151618]/8 dark:border-white/10">
                            <Row class="w-full items-center">
                              <Text
                                style={{ fontFamily: geist }}
                                class="text-[12px] font-medium"
                              >
                                {source.name}
                              </Text>
                              <Spacer />
                              {onOffToggle(
                                source.enabled,
                                actions.toggleBrowserSource(source.id),
                                'spark-browser-enabled',
                                'spark-browser-disabled',
                              )}
                            </Row>
                          </Container>
                        ),
                        { key: source => source.id },
                      )}
                    </Column>
                  </Column>
                </Container>
                <Container class={CARD}>
                  <Column class="w-full gap-2">
                    <Row class="w-full items-center">
                      <Text style={{ fontFamily: geist }} class={TITLE}>
                        {tx('GitHub Token', 'GitHub 令牌')}
                      </Text>
                      <Spacer />
                      {model.github_token_saved.branch(
                        <Row class="gap-1 items-center">
                          <CheckCircleIcon
                            weight="fill"
                            className="size-3.5 text-[#1e8241]"
                          />
                          <Text
                            style={{ fontFamily: geist }}
                            class="text-[11px] text-[#1e8241]"
                          >
                            {tx('Saved', '已保存')}
                          </Text>
                        </Row>,
                      )}
                    </Row>
                    <Row class="w-full gap-2 items-center">
                      <KitInput
                        id="github-token"
                        placeholder="ghp_…"
                        value={tokenDraft}
                        onChange={setTokenDraft}
                        secure
                        className={FIELD}
                      />
                      <KitButton
                        variant="primary"
                        size="sm"
                        onClick={actions.saveGithubToken(tokenDraft)}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium text-white"
                        >
                          {tx('Save', '保存')}
                        </Text>
                      </KitButton>
                    </Row>
                  </Column>
                </Container>
              </Show>

              <Show when={settingsTab.eq('snippets')}>
                <Container class={CARD}>
                  <Column class="w-full gap-2">
                    <Row class="w-full items-center">
                      {model.snippet_id.isEmpty().branch(
                        <Text style={{ fontFamily: geist }} class={TITLE}>
                          {tx('New Snippet', '新建片段')}
                        </Text>,
                        <Text style={{ fontFamily: geist }} class={TITLE}>
                          {tx('Edit Snippet', '编辑片段')}
                        </Text>,
                      )}
                      <Spacer />
                      <Button
                        class="px-1.5 py-0.5"
                        onClick={batch(
                          actions.clearSnippetDraft,
                          focus('snippet-name'),
                        )}
                      >
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('Clear', '清空')}
                        </Text>
                      </Button>
                    </Row>
                    <Row class="w-full gap-2">
                      <Column class="w-full gap-1">
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('Name', '名称')}
                        </Text>
                        <KitInput
                          id="snippet-name"
                          placeholder="Daily Standup"
                          value={model.snippet_name}
                          onChange={actions.setSnippetName}
                          className={FIELD}
                        />
                      </Column>
                      <Column class="w-full gap-1">
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('Keywords', '关键词')}
                        </Text>
                        <KitInput
                          id="snippet-keywords"
                          placeholder="standup, daily"
                          value={model.snippet_keywords}
                          onChange={actions.setSnippetKeywords}
                          className={FIELD}
                        />
                      </Column>
                    </Row>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {tx('Snippet Body', '片段正文')}
                    </Text>
                    <Container class="w-full h-[88px] px-2 py-1.5 rounded-[10px] bg-[#f1f4f7]/90 dark:bg-white/6 border border-[#151618]/10 dark:border-white/12 overflow-hidden">
                      <TextEditor
                        content={model.snippet_body}
                        placeholder="Date: {date}"
                        onAction={actions.setSnippetBody}
                        class="text-[12px]"
                      />
                    </Container>
                    <Row class="w-full items-center">
                      <Row class="gap-1.5 items-center">
                        {chip('{date}', actions.appendSnippetToken('{date}'))}
                        {chip('{time}', actions.appendSnippetToken('{time}'))}
                        {chip(
                          '{clipboard}',
                          actions.appendSnippetToken('{clipboard}'),
                        )}
                        {chip(
                          SNIPPET_PLACEHOLDER,
                          actions.appendSnippetToken(SNIPPET_PLACEHOLDER),
                        )}
                      </Row>
                      <Spacer />
                      <KitButton
                        variant="primary"
                        size="sm"
                        onClick={actions.saveSnippet}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium text-white"
                        >
                          {tx('Save Snippet', '保存片段')}
                        </Text>
                      </KitButton>
                    </Row>
                  </Column>
                </Container>
                <Container class={CARD}>
                  <Column class="w-full gap-2">
                    <Text style={{ fontFamily: geist }} class={TITLE}>
                      {tx(
                        'Import VS Code / Neovim Snippets',
                        '导入 VS Code / Neovim 片段',
                      )}
                    </Text>
                    {model.snippet_sources.isEmpty().branch(
                      <Text style={{ fontFamily: geist }} class={HINT}>
                        {tx('No snippet directories found', '没有找到片段目录')}
                      </Text>,
                      <Column class="w-full gap-2">
                        {model.snippet_sources.each(
                          source => (
                            <Row class="w-full gap-2 items-center">
                              <Column class="gap-0.5">
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[12px] font-medium"
                                >
                                  {source.label}
                                </Text>
                                <Text
                                  style={{ fontFamily: geistMono }}
                                  class={HINT}
                                >
                                  {source.file_count}
                                </Text>
                              </Column>
                              <Spacer />
                              <KitButton
                                variant="primary"
                                size="sm"
                                onClick={actions.importSnippetSource(
                                  source.path,
                                )}
                              >
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[12px] font-medium text-white"
                                >
                                  {tx('Import', '导入')}
                                </Text>
                              </KitButton>
                              <KitButton
                                variant="glass"
                                size="sm"
                                onClick={actions.openSnippetSource(source.path)}
                              >
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="text-[12px] font-medium"
                                >
                                  {tx('Open JSON', '打开 JSON')}
                                </Text>
                              </KitButton>
                            </Row>
                          ),
                          { key: source => source.id },
                        )}
                      </Column>,
                    )}
                  </Column>
                </Container>
                <Row class="w-full items-center">
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    {tx('Saved to snippets.json', '已保存到 snippets.json')}
                  </Text>
                  <Spacer />
                  <KitButton
                    variant="glass"
                    size="sm"
                    onClick={actions.openSnippetsFile}
                  >
                    <Row class="gap-1 items-center">
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[12px] font-medium"
                      >
                        {tx('Open JSON', '打开 JSON')}
                      </Text>
                      <ArrowSquareOutIcon className={`size-3.5 ${MUTED}`} />
                    </Row>
                  </KitButton>
                </Row>
                {model.snippets.isEmpty().branch(
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    {tx('No snippets yet', '还没有片段')}
                  </Text>,
                  <Column class="w-full">
                    {model.snippets.each(
                      snippet => (
                        <Container class="w-full py-2 border-b border-[#151618]/8 dark:border-white/8">
                          <Row class="w-full gap-2 items-center">
                            <Column class="gap-0.5">
                              <Text style={{ fontFamily: geist }} class={TITLE}>
                                {snippet.name}
                              </Text>
                              <Row class="gap-1 items-center">
                                {snippet.keywords.each(
                                  keyword => (
                                    <Text
                                      style={{ fontFamily: geistMono }}
                                      class={HINT}
                                    >
                                      {keyword}
                                    </Text>
                                  ),
                                  { key: keyword => keyword },
                                )}
                              </Row>
                              <Text
                                style={{ fontFamily: geistMono }}
                                class={HINT}
                              >
                                {snippet.body_preview}
                              </Text>
                            </Column>
                            <Spacer />
                            <Button
                              class="w-6 h-6"
                              onClick={batch(
                                actions.editSnippet(snippet.id),
                                focus('snippet-name'),
                              )}
                            >
                              <PencilSimpleIcon
                                className={`size-3.5 ${MUTED}`}
                              />
                            </Button>
                            <Button
                              class="w-6 h-6"
                              onClick={actions.deleteSnippet(snippet.id)}
                            >
                              <TrashIcon className="size-3.5 text-[#9f403d]" />
                            </Button>
                          </Row>
                        </Container>
                      ),
                      { key: snippet => snippet.id },
                    )}
                  </Column>,
                )}
              </Show>

              <Show when={settingsTab.eq('quicklinks')}>
                <Container class={CARD}>
                  <Column class="w-full gap-2">
                    <Row class="w-full items-center">
                      {model.quicklink_id.isEmpty().branch(
                        <Text style={{ fontFamily: geist }} class={TITLE}>
                          {tx('New Quicklink', '新建快速链接')}
                        </Text>,
                        <Text style={{ fontFamily: geist }} class={TITLE}>
                          {tx('Edit Quicklink', '编辑快速链接')}
                        </Text>,
                      )}
                      <Spacer />
                      <Button
                        class="px-1.5 py-0.5"
                        onClick={actions.clearQuicklinkDraft}
                      >
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('Clear', '清空')}
                        </Text>
                      </Button>
                    </Row>
                    <Row class="w-full gap-2">
                      <Column class="w-full gap-1">
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('Name', '名称')}
                        </Text>
                        <KitInput
                          id="quicklink-name"
                          value={model.quicklink_name}
                          onChange={actions.setQuicklinkName}
                          className={FIELD}
                        />
                      </Column>
                      <Column class="w-full gap-1">
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('Keyword', '关键词')}
                        </Text>
                        <KitInput
                          id="quicklink-keyword"
                          value={model.quicklink_keyword}
                          onChange={actions.setQuicklinkKeyword}
                          className={FIELD}
                        />
                      </Column>
                    </Row>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {tx('URL Template', 'URL 模板')}
                    </Text>
                    <KitInput
                      id="quicklink-url"
                      placeholder="https://example.com/search?q={query}"
                      value={model.quicklink_url}
                      onChange={actions.setQuicklinkUrl}
                      className={FIELD}
                    />
                    <Row class="w-full items-center">
                      <Row class="gap-1.5 items-center">
                        {chip(
                          '{query}',
                          actions.appendQuicklinkToken('{query}'),
                        )}
                        {chip(
                          '{raw_query}',
                          actions.appendQuicklinkToken('{raw_query}'),
                        )}
                      </Row>
                      <Spacer />
                      <KitButton
                        variant="primary"
                        size="sm"
                        onClick={actions.saveQuicklink}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium text-white"
                        >
                          {tx('Save Quicklink', '保存快速链接')}
                        </Text>
                      </KitButton>
                    </Row>
                  </Column>
                </Container>
                <Row class="w-full items-center">
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    {tx('Saved to quicklinks.json', '已保存到 quicklinks.json')}
                  </Text>
                  <Spacer />
                  <KitButton
                    variant="glass"
                    size="sm"
                    onClick={actions.openQuicklinksFile}
                  >
                    <Text
                      style={{ fontFamily: geist }}
                      class="text-[12px] font-medium"
                    >
                      {tx('Open JSON', '打开 JSON')}
                    </Text>
                  </KitButton>
                </Row>
                {model.quicklinks.isEmpty().branch(
                  <Text style={{ fontFamily: geist }} class={HINT}>
                    {tx('No quicklinks yet', '还没有快速链接')}
                  </Text>,
                  <Column class="w-full">
                    {model.quicklinks.each(
                      link => (
                        <Container class="w-full py-2 border-b border-[#151618]/8 dark:border-white/8">
                          <Row class="w-full gap-2 items-center">
                            <Column class="gap-0.5">
                              <Text style={{ fontFamily: geist }} class={TITLE}>
                                {link.name}
                              </Text>
                              <Text
                                style={{ fontFamily: geistMono }}
                                class={HINT}
                              >
                                {link.keyword}
                              </Text>
                              <Text
                                style={{ fontFamily: geistMono }}
                                class={HINT}
                              >
                                {link.url_template}
                              </Text>
                            </Column>
                            <Spacer />
                            <Button
                              class="w-6 h-6"
                              onClick={actions.editQuicklink(link.id)}
                            >
                              <PencilSimpleIcon
                                className={`size-3.5 ${MUTED}`}
                              />
                            </Button>
                            <Button
                              class="w-6 h-6"
                              onClick={actions.deleteQuicklink(link.id)}
                            >
                              <TrashIcon className="size-3.5 text-[#9f403d]" />
                            </Button>
                          </Row>
                        </Container>
                      ),
                      { key: link => link.id },
                    )}
                  </Column>,
                )}
              </Show>

              <Show when={settingsTab.eq('sync')}>
                <Container class={CARD}>
                  <Column class="w-full gap-2">
                    <Text style={{ fontFamily: geist }} class={TITLE}>
                      {tx('WebDAV Config Sync', 'WebDAV 配置同步')}
                    </Text>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {tx(
                        'Encrypted totp_vault.enc.json syncs as ciphertext.',
                        '加密的 totp_vault.enc.json 会以密文同步。',
                      )}
                    </Text>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {tx('Server URL', '服务器 URL')}
                    </Text>
                    <KitInput
                      id="webdav-url"
                      value={model.webdav_server_url}
                      onChange={actions.setWebdavServerUrl}
                      placeholder="https://dav.example.com/remote.php/dav/files/user/"
                      className={FIELD}
                    />
                    <Row class="w-full gap-2">
                      <Column class="w-full gap-1">
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('Username', '用户名')}
                        </Text>
                        <KitInput
                          id="webdav-user"
                          value={model.webdav_username}
                          onChange={actions.setWebdavUsername}
                          className={FIELD}
                        />
                      </Column>
                      <Column class="w-full gap-1">
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx('Password', '密码')}
                        </Text>
                        <KitInput
                          id="webdav-password"
                          value={model.webdav_password}
                          onChange={actions.setWebdavPassword}
                          secure
                          className={FIELD}
                        />
                      </Column>
                    </Row>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {tx('Remote Path', '远程路径')}
                    </Text>
                    <KitInput
                      id="webdav-path"
                      value={model.webdav_remote_path}
                      onChange={actions.setWebdavRemotePath}
                      className={FIELD}
                    />
                    <Row class="w-full items-center">
                      <Column class="gap-0.5">
                        <Text style={{ fontFamily: geist }} class={TITLE}>
                          {tx('Auto-Sync', '自动同步')}
                        </Text>
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          {tx(
                            'Push local changes and pull remote changes in the background',
                            '在后台推送本地更改并拉取远程更改',
                          )}
                        </Text>
                      </Column>
                      <Spacer />
                      <Switch
                        checked={model.webdav_auto_sync}
                        onToggle={actions.toggleWebdavAutoSync}
                      />
                    </Row>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {model.webdav_last_status}
                    </Text>
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      {model.webdav_last_sync}
                    </Text>
                    <Row class="w-full gap-2 items-center">
                      <KitButton
                        variant="primary"
                        size="sm"
                        onClick={actions.saveWebdav}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium text-white"
                        >
                          {tx('Save', '保存')}
                        </Text>
                      </KitButton>
                      <KitButton
                        variant="glass"
                        size="sm"
                        onClick={actions.testWebdav}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium"
                        >
                          {tx('Test Connection', '测试连接')}
                        </Text>
                      </KitButton>
                      <KitButton
                        variant="glass"
                        size="sm"
                        onClick={actions.pushWebdav}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium"
                        >
                          {tx('Push Now', '立即推送')}
                        </Text>
                      </KitButton>
                      <KitButton
                        variant="glass"
                        size="sm"
                        onClick={actions.pullWebdav}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[12px] font-medium"
                        >
                          {tx('Pull & Restore', '拉取并恢复')}
                        </Text>
                      </KitButton>
                    </Row>
                  </Column>
                </Container>
              </Show>
              {model.status_toast
                .isEmpty()
                .not()
                .branch(
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                  >
                    {model.status_toast}
                  </Text>,
                )}
            </Column>
          </ScrollArea>
        </Column>
      </Row>
    </Container>
  );
}
