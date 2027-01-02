import {
  Button,
  batch,
  Column,
  Container,
  Row,
  ScrollArea,
  Spacer,
  Switch,
  Text,
  useTheme,
} from '@draki/core';
import { PushPinIcon } from '@phosphor-icons/react/dist/ssr/PushPin';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { CHOICE_BTN, ROW_CLS } from './classes';
import { RowIcon } from './row-icon';

function RowInner(row: Parameters<typeof RowIcon>[0]) {
  return (
    <Row class="w-full items-center gap-2.5">
      {model.vim_normal.and(row.index_label.isEmpty().not()).branch(
        <Container class="w-5 h-5 items-center content-center rounded bg-[#f59e0b]/22 border border-[#f59e0b]/45">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10px] font-bold text-[#b45309] dark:text-[#fde68a]"
          >
            {row.index_label}
          </Text>
        </Container>,
        RowIcon(row),
      )}

      <Column class="w-[210px] gap-0.5 overflow-hidden">
        <Row class="w-full items-center gap-1">
          {row.is_pinned.branch(
            <PushPinIcon
              weight="fill"
              className="size-3 shrink-0 text-[#005cd4] dark:text-[#66b1ff]"
            />,
            <Container />,
          )}
          <Text
            style={{ fontFamily: geist }}
            class="truncate text-[12.5px] font-medium text-[#111318] dark:text-[#f2f4f8]"
          >
            {row.title}
          </Text>
        </Row>
        <Text
          style={{ fontFamily: geist }}
          class="truncate text-[10.5px] text-[#5a5c60] dark:text-[#8c93a6]"
        >
          {row.subtitle}
        </Text>
      </Column>

      <Spacer />

      {row.control_kind.isEmpty().branch(
        <Container class="px-1.5 py-0.5 rounded-md bg-black/5 dark:bg-white/8">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10px] text-[#4b5563] dark:text-[#b4bccd]"
          >
            {row.badge}
          </Text>
        </Container>,
        <Container />,
      )}
    </Row>
  );
}

export function ResultList() {
  const theme = useTheme();
  return (
    <ScrollArea class="w-[366px] h-full p-2">
      <Column class="w-full gap-1">
        {model.items.each(row => (
          <Row class="w-full items-center gap-1">
            {row.is_selected.and(row.control_key.eq('dark_mode')).branch(
              row.control_on.branch(
                <Button
                  data-active={row.is_selected}
                  onClick={batch(
                    actions.selectById(row.id),
                    theme.set('light'),
                  )}
                  class={ROW_CLS}
                >
                  {RowInner(row)}
                </Button>,
                <Button
                  data-active={row.is_selected}
                  onClick={batch(actions.selectById(row.id), theme.set('dark'))}
                  class={ROW_CLS}
                >
                  {RowInner(row)}
                </Button>,
              ),
              <Button
                data-active={row.is_selected}
                onClick={actions.selectById(row.id)}
                class={ROW_CLS}
              >
                {RowInner(row)}
              </Button>,
            )}

            {row.control_kind.eq('toggle').branch(
              <Container class="pr-1">
                {row.control_key
                  .eq('dark_mode')
                  .branch(
                    row.control_on.branch(
                      <Switch
                        checked={row.control_on}
                        onToggle={batch(
                          actions.toggleControl(row.control_key),
                          theme.set('light'),
                        )}
                      />,
                      <Switch
                        checked={row.control_on}
                        onToggle={batch(
                          actions.toggleControl(row.control_key),
                          theme.set('dark'),
                        )}
                      />,
                    ),
                    <Switch
                      checked={row.control_on}
                      onToggle={actions.toggleControl(row.control_key)}
                    />,
                  )}
              </Container>,
              row.control_kind.eq('choices').branch(
                <Row class="items-center gap-1 pr-1">
                  <Button
                    data-active={row.control_value.eq(row.choice_a)}
                    onClick={actions.chooseControl(row.choice_a_payload)}
                    class={CHOICE_BTN}
                  >
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#111318] dark:text-[#f4f5f8]"
                    >
                      {row.choice_a}
                    </Text>
                  </Button>
                  <Button
                    data-active={row.control_value.eq(row.choice_b)}
                    onClick={actions.chooseControl(row.choice_b_payload)}
                    class={CHOICE_BTN}
                  >
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#111318] dark:text-[#f4f5f8]"
                    >
                      {row.choice_b}
                    </Text>
                  </Button>
                  <Button
                    data-active={row.control_value.eq(row.choice_c)}
                    onClick={actions.chooseControl(row.choice_c_payload)}
                    class={CHOICE_BTN}
                  >
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[10px] text-[#111318] dark:text-[#f4f5f8]"
                    >
                      {row.choice_c}
                    </Text>
                  </Button>
                </Row>,
                <Container />,
              ),
            )}
          </Row>
        ))}
      </Column>
    </ScrollArea>
  );
}
