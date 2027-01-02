import {
  type BoolExpr,
  Button,
  Column,
  Container,
  type EventHandler,
  Row,
  Spacer,
  Text,
} from '@draki/core';
import { BookmarkSimpleIcon } from '@phosphor-icons/react/dist/ssr/BookmarkSimple';
import { BookOpenIcon } from '@phosphor-icons/react/dist/ssr/BookOpen';
import { CloudArrowUpIcon } from '@phosphor-icons/react/dist/ssr/CloudArrowUp';
import { CodeIcon } from '@phosphor-icons/react/dist/ssr/Code';
import { KeyboardIcon } from '@phosphor-icons/react/dist/ssr/Keyboard';
import { LightningIcon } from '@phosphor-icons/react/dist/ssr/Lightning';
import { LinkSimpleIcon } from '@phosphor-icons/react/dist/ssr/LinkSimple';
import { PlugIcon } from '@phosphor-icons/react/dist/ssr/Plug';
import { ShieldCheckIcon } from '@phosphor-icons/react/dist/ssr/ShieldCheck';
import { SlidersHorizontalIcon } from '@phosphor-icons/react/dist/ssr/SlidersHorizontal';
import { geist, geistMono } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { NAV_ITEM } from './styles';

export interface SidebarCounts {
  plugins: unknown;
  snippets: unknown;
  quicklinks: unknown;
  marks: unknown;
}

export function SettingsSidebar({
  isTabActive,
  onSelectTab,
  onOpenHelp,
  inHelp,
  counts,
}: {
  isTabActive: (tab: string) => BoolExpr | boolean;
  onSelectTab: (tab: string) => EventHandler;
  onOpenHelp: EventHandler;
  inHelp: BoolExpr | boolean;
  counts: SidebarCounts;
}) {
  const { t } = useSparkI18n();
  return (
    <Container class="w-[184px] shrink-0 h-full bg-[#f1f4f7] dark:bg-[#0c0f10]">
      <Column class="w-full h-full px-3 py-4">
        <Column class="w-full gap-5">
          <Row class="w-full gap-2.5 px-1.5 items-center">
            <Container class="w-7 h-7 rounded-lg bg-[#0059c5] items-center content-center">
              <LightningIcon weight="fill" className="size-4 text-white" />
            </Container>
            <Column class="gap-0.5">
              <Text
                style={{ fontFamily: geist }}
                class="text-[13px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
              >
                {t('settings.product')}
              </Text>
              <Text
                data-testid="spark-settings-title"
                style={{ fontFamily: geist }}
                class="text-[11px] text-[#586065] dark:text-[#9b9d9f]"
              >
                {t('settings.title')}
              </Text>
            </Column>
          </Row>
          <Column class="w-full gap-1">
            <Button
              data-testid="spark-tab-general"
              data-active={isTabActive('general')}
              class={NAV_ITEM}
              onClick={onSelectTab('general')}
            >
              <Row class="w-full items-center gap-2">
                <SlidersHorizontalIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.general')}
                </Text>
              </Row>
            </Button>
            <Button
              data-testid="spark-tab-hotkeys"
              data-active={isTabActive('hotkeys')}
              class={NAV_ITEM}
              onClick={onSelectTab('hotkeys')}
            >
              <Row class="w-full items-center gap-2">
                <KeyboardIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.hotkeys')}
                </Text>
              </Row>
            </Button>
            <Button
              data-testid="spark-tab-plugins"
              data-active={isTabActive('plugins')}
              class={NAV_ITEM}
              onClick={onSelectTab('plugins')}
            >
              <Row class="w-full items-center gap-2">
                <PlugIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.plugins')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#586065] dark:text-[#a8adb5]"
                >
                  {counts.plugins}
                </Text>
              </Row>
            </Button>
            <Button
              data-testid="spark-tab-permissions"
              data-active={isTabActive('permissions')}
              class={NAV_ITEM}
              onClick={onSelectTab('permissions')}
            >
              <Row class="w-full items-center gap-2">
                <ShieldCheckIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.permissions')}
                </Text>
              </Row>
            </Button>
            <Button
              data-testid="spark-tab-snippets"
              data-active={isTabActive('snippets')}
              class={NAV_ITEM}
              onClick={onSelectTab('snippets')}
            >
              <Row class="w-full items-center gap-2">
                <CodeIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.snippets')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#586065] dark:text-[#a8adb5]"
                >
                  {counts.snippets}
                </Text>
              </Row>
            </Button>
            <Button
              data-testid="spark-tab-quicklinks"
              data-active={isTabActive('quicklinks')}
              class={NAV_ITEM}
              onClick={onSelectTab('quicklinks')}
            >
              <Row class="w-full items-center gap-2">
                <LinkSimpleIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.quicklinks')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#586065] dark:text-[#a8adb5]"
                >
                  {counts.quicklinks}
                </Text>
              </Row>
            </Button>
            <Button
              data-testid="spark-tab-marks"
              data-active={isTabActive('marks')}
              class={NAV_ITEM}
              onClick={onSelectTab('marks')}
            >
              <Row class="w-full items-center gap-2">
                <BookmarkSimpleIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.marks')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#586065] dark:text-[#a8adb5]"
                >
                  {counts.marks}
                </Text>
              </Row>
            </Button>
            <Button
              data-testid="spark-tab-sync"
              data-active={isTabActive('sync')}
              class={NAV_ITEM}
              onClick={onSelectTab('sync')}
            >
              <Row class="w-full items-center gap-2">
                <CloudArrowUpIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.sync')}
                </Text>
              </Row>
            </Button>
            <Button
              data-testid="spark-tab-help"
              data-active={inHelp}
              class={NAV_ITEM}
              onClick={onOpenHelp}
            >
              <Row class="w-full items-center gap-2">
                <BookOpenIcon className="size-4 text-[#586065] dark:text-[#b4b7be]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-medium"
                >
                  {t('settings.nav.help')}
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
          {t('settings.saved')}
        </Text>
      </Column>
    </Container>
  );
}
