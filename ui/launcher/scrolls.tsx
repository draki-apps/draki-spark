import { type BoolExpr, type DrakiChild, ScrollArea } from '@draki/core';
import { model } from '../../app/.draki/page.gen';

export function backgroundScroll(
  enabled: BoolExpr,
  testId: string,
  className: string,
  render: () => DrakiChild,
) {
  return (
    <ScrollArea
      id={testId}
      data-testid={testId}
      disabled={enabled.not()}
      class={className}
    >
      {render()}
    </ScrollArea>
  );
}

const RESULT_LIST_CLASS = 'w-full h-full px-2.5 py-2 gap-1';

export function resultsScroll(enabled: BoolExpr, render: () => DrakiChild) {
  return (
    <ScrollArea
      id="spark-results"
      data-testid="spark-results"
      scrollToIndex={model.selected_index}
      disabled={enabled.not()}
      class={RESULT_LIST_CLASS}
    >
      {render()}
    </ScrollArea>
  );
}
