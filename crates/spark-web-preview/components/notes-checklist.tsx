import {
  Button,
  Column,
  Container,
  type ListExpr,
  Row,
  Text,
} from '@draki/core';
import { GpuiMarkdown } from '@draki/gpui-core';
import { ArrowsClockwiseIcon } from '@phosphor-icons/react/dist/ssr/ArrowsClockwise';
import { CheckSquareIcon } from '@phosphor-icons/react/dist/ssr/CheckSquare';
import { SquareIcon } from '@phosphor-icons/react/dist/ssr/Square';
import {
  actions,
  model,
  type NoteBlockDisplayExpr,
} from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { SYNC_NOW_CHIP, TASK_CHECK_ROW } from './classes';

function renderTaskInner(block: NoteBlockDisplayExpr) {
  return (
    <Row class="w-full items-start gap-2">
      {block.checked.branch(
        <CheckSquareIcon
          weight="fill"
          className="size-4 shrink-0 text-[#16a34a] dark:text-[#4ade80]"
        />,
        <SquareIcon className="size-4 shrink-0 text-[#6b7280] dark:text-[#94a3b8]" />,
      )}
      {block.checked.branch(
        <Text
          style={{ fontFamily: geist }}
          class="flex-1 min-w-0 text-[12.5px] line-through text-[#6b7280] dark:text-[#7c8496]"
        >
          {block.text}
        </Text>,
        <Text
          style={{ fontFamily: geist }}
          class="flex-1 min-w-0 text-[12.5px] text-[#111318] dark:text-[#eceef4]"
        >
          {block.text}
        </Text>,
      )}
    </Row>
  );
}

export function NotesChecklistBlocks({
  blocks,
}: {
  blocks: ListExpr<NoteBlockDisplayExpr>;
}) {
  return (
    <Column class="w-full gap-1">
      {blocks.each(
        block =>
          block.is_task.branch(
            <Button
              data-active={block.checked}
              onClick={actions.toggleNoteTask(block.toggle_payload)}
              class={TASK_CHECK_ROW}
            >
              {block.indent_level
                .eq(0)
                .branch(
                  renderTaskInner(block),
                  block.indent_level
                    .eq(1)
                    .branch(
                      <Container class="w-full pl-4">
                        {renderTaskInner(block)}
                      </Container>,
                      <Container class="w-full pl-8">
                        {renderTaskInner(block)}
                      </Container>,
                    ),
                )}
            </Button>,
            <Container class="w-full px-1 py-0.5">
              <GpuiMarkdown
                source={block.markdown}
                selectable
                class="w-full text-[12.5px] text-[#111318] dark:text-[#e6eaf2]"
              />
            </Container>,
          ),
        { key: block => block.key },
      )}
    </Column>
  );
}

export function WebdavStatusPill({ compact = false }: { compact?: boolean }) {
  const isSynced = model.webdav_status.eq('synced');
  return (
    <Row class="shrink-0 items-center gap-1.5">
      {isSynced.branch(
        <Container class="w-2 h-2 rounded-full bg-[#16a34a] dark:bg-[#4ade80]" />,
        <Container class="w-2 h-2 rounded-full bg-[#2b8cff] dark:bg-[#60a5fa]" />,
      )}
      {compact ? (
        <Text
          style={{ fontFamily: geistMono }}
          class="text-[10px] text-[#4b5563] dark:text-[#9ca3af]"
        >
          {isSynced.select('WebDAV Synced', 'Pending Push')}
        </Text>
      ) : (
        <Text
          style={{ fontFamily: geistMono }}
          class="text-[10.5px] text-[#374151] dark:text-[#b4bccd]"
        >
          {model.webdav_label}
        </Text>
      )}
      <Button onClick={actions.syncWebdavNow} class={SYNC_NOW_CHIP}>
        <Row class="items-center gap-1">
          <ArrowsClockwiseIcon className="size-3 text-[#005cd4] dark:text-[#66b1ff]" />
          <Text
            style={{ fontFamily: geist }}
            class="text-[10px] font-medium text-[#151821] dark:text-[#e6eaf2]"
          >
            Sync
          </Text>
        </Row>
      </Button>
    </Row>
  );
}
