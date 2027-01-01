import { Button, Column, Container, Row, Spacer, Text } from '@draki/core';
import { KitBadge, KitButton } from '@draki/gpui-kit';
import { BookmarkSimpleIcon, TrashIcon } from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { helpButton } from './bits';
import { CARD, HINT, TITLE } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function MarksPanel({ tx }: { tx: Tx }) {
  return (
    <Column class="w-full gap-3.5">
      <Container class={CARD}>
        <Column class="w-full gap-2">
          <Row class="w-full gap-2 items-center">
            <BookmarkSimpleIcon className="size-4 text-[#b45309] dark:text-[#fbbf24]" />
            <Text
              style={{ fontFamily: geist }}
              class={`${TITLE} flex-1 min-w-0 truncate`}
            >
              {tx('Global Single-Letter Marks', '全局单字母标记')}
            </Text>
            {helpButton(
              'spark-marks-help-btn',
              tx('Help', '帮助'),
              actions.openHelp('marks'),
            )}
          </Row>
          <Text style={{ fontFamily: geist }} class={HINT}>
            {tx(
              "Press Esc to enter Normal mode, then m + a–z to pin any file, folder, app, or URL. Press ' + a–z (or type mk / ') to jump back instantly.",
              "按 Esc 进入普通模式，按 m + a–z 将任意文件、文件夹、应用或网址固定到单字母槽位。按 ' + a–z（或输入 mk / '）即可瞬间跳转。",
            )}
          </Text>
        </Column>
      </Container>
      <Row class="w-full px-1 items-center">
        <Text style={{ fontFamily: geist }} class={HINT}>
          {tx('Saved to marks.json', '已保存到 marks.json')}
        </Text>
        <Spacer />
        <KitButton variant="glass" size="sm" onClick={actions.openMarksFile}>
          <Text style={{ fontFamily: geist }} class="text-[12px] font-medium">
            {tx('Open JSON', '打开 JSON')}
          </Text>
        </KitButton>
      </Row>
      {model.marks.isEmpty().branch(
        <Text
          data-testid="spark-marks-empty"
          style={{ fontFamily: geist }}
          class={HINT}
        >
          {tx('No marks pinned yet', '还没有固定任何标记')}
        </Text>,
        <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
          <Column class="w-full">
            {model.marks.each(
              mark => (
                <Container
                  data-testid="spark-settings-mark-row"
                  class="w-full px-4 py-3 border-t border-[#151618]/8 dark:border-white/8"
                >
                  <Row class="w-full gap-3 items-center">
                    <Container class="shrink-0 px-2 py-0.5 rounded-full bg-[#f59e0b]/14 border border-[#f59e0b]/35">
                      <Text
                        data-testid="spark-settings-mark-slot"
                        style={{ fontFamily: geistMono }}
                        class="text-[12px] font-bold text-[#9a5b00] dark:text-[#fde68a]"
                      >
                        '{mark.slot}
                      </Text>
                    </Container>
                    <Column class="flex-1 min-w-0 gap-1">
                      <Row class="w-full gap-2 items-center">
                        <Text
                          style={{ fontFamily: geist }}
                          class={`${TITLE} truncate`}
                        >
                          {mark.label}
                        </Text>
                        <KitBadge
                          variant="glass"
                          className="shrink-0 px-1.5 py-0.5 text-[10px]"
                        >
                          {mark.kind}
                        </KitBadge>
                      </Row>
                      <Text
                        style={{ fontFamily: geistMono }}
                        class={`${HINT} truncate`}
                      >
                        {mark.target}
                      </Text>
                    </Column>
                    <Button
                      data-testid="spark-mark-delete-btn"
                      class="w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
                      onClick={actions.deleteMark(mark.slot)}
                    >
                      <TrashIcon className="size-3.5 text-[#9f403d]" />
                    </Button>
                  </Row>
                </Container>
              ),
              { key: mark => mark.slot },
            )}
          </Column>
        </Container>,
      )}
    </Column>
  );
}
