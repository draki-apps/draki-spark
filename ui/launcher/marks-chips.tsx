import {
  Button,
  Container,
  Row,
  type StrExpr,
  Text,
  Tooltip,
} from '@draki/core';
import { actions, model } from '../../app/.draki/page.gen';
import { geistMono } from '../../app/fonts.ts';

function markKindDot(kind: StrExpr) {
  return kind
    .eq('dir')
    .branch(
      <Container class="w-1.5 h-1.5 rounded-full bg-[#f59e0b]" />,
      kind
        .eq('file')
        .branch(
          <Container class="w-1.5 h-1.5 rounded-full bg-[#0ea5e9]" />,
          kind
            .eq('app')
            .branch(
              <Container class="w-1.5 h-1.5 rounded-full bg-[#8b5cf6]" />,
              <Container class="w-1.5 h-1.5 rounded-full bg-[#10b981]" />,
            ),
        ),
    );
}

export function MarksChips() {
  const showChips = model.mark_chips
    .isEmpty()
    .not()
    .and(
      model.mark_mode
        .isEmpty()
        .not()
        .or(model.query_input.isEmpty().and(model.trigger_kind.eq('none'))),
    );
  return showChips.branch(
    <Row data-testid="spark-marks-chips" class="shrink-0 items-center gap-1">
      {model.mark_chips.each(
        chip => (
          <Container class="shrink-0">
            <Tooltip content={chip.label.concat(' · ').concat(chip.target)}>
              <Button
                data-testid="spark-mark-chip"
                class="shrink-0 px-2 py-0.5 rounded-full bg-[#f59e0b]/12 border border-[#f59e0b]/35 hover:bg-[#f59e0b]/22 dark:bg-[#fbbf24]/14 dark:border-[#fbbf24]/35 dark:hover:bg-[#fbbf24]/24"
                onClick={actions.jumpMarkSlot(chip.slot)}
              >
                <Row class="gap-1 items-center">
                  {markKindDot(chip.kind)}
                  <Text
                    data-testid="spark-mark-chip-slot"
                    style={{ fontFamily: geistMono }}
                    class="text-[11px] font-semibold whitespace-nowrap text-[#9a5b00] dark:text-[#fde68a]"
                  >
                    '{chip.slot}
                  </Text>
                </Row>
              </Button>
            </Tooltip>
          </Container>
        ),
        { key: chip => chip.slot },
      )}
    </Row>,
  );
}
