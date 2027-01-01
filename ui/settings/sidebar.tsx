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
import { NAV_ITEM } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export interface SidebarCounts {
  plugins: unknown;
  snippets: unknown;
  quicklinks: unknown;
  marks: unknown;
}

export function SettingsSidebar({
  tx,
  productTitle,
  isTabActive,
  onSelectTab,
  onOpenHelp,
  inHelp,
  counts,
}: {
  tx: Tx;
  productTitle: unknown;
  isTabActive: (tab: string) => BoolExpr | boolean;
  onSelectTab: (tab: string) => EventHandler;
  onOpenHelp: EventHandler;
  inHelp: BoolExpr | boolean;
  counts: SidebarCounts;
}) {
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
                {productTitle}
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
                  {tx('General', '通用')}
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
                  {tx('Hotkeys', '快捷键')}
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
                  {tx('Plugins', '插件')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#586065]"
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
                  {tx('Permissions', '权限')}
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
                  {tx('Snippets', '片段')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#586065]"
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
                  {tx('Quicklinks', '快速链接')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#586065]"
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
                  {tx('Marks', '标记')}
                </Text>
                <Spacer />
                <Text
                  style={{ fontFamily: geistMono }}
                  class="text-[10px] text-[#586065]"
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
                  {tx('Sync', '同步')}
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
                  {tx('Help', '帮助')}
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
  );
}
