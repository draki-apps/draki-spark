import {
  type BoolExpr,
  Column,
  Container,
  type DrakiChild,
  ScrollArea,
} from '@draki/core';

export function backgroundScroll(
  enabled: BoolExpr,
  testId: string,
  className: string,
  render: () => DrakiChild,
) {
  return enabled.branch(
    <ScrollArea id={testId} data-testid={testId} class={className}>
      {render()}
    </ScrollArea>,
    <Container data-testid={testId} class="w-full h-full overflow-hidden">
      {render()}
    </Container>,
  );
}

const RESULT_LIST_CLASS = 'w-full h-full px-2.5 py-2 gap-1';

export function resultsScroll(enabled: BoolExpr, render: () => DrakiChild) {
  return enabled.branch(
    <ScrollArea
      id="spark-results"
      data-testid="spark-results"
      class={RESULT_LIST_CLASS}
    >
      {render()}
    </ScrollArea>,
    <Container
      data-testid="spark-results"
      class="w-full h-full overflow-hidden"
    >
      <Column class={RESULT_LIST_CLASS}>{render()}</Column>
    </Container>,
  );
}
