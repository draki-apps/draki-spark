import {
  type BoolExpr,
  Container,
  Row,
  type StrInput,
  Text,
} from '@draki/core';
import { Motion, springs } from '@draki/motion';
import { geist } from '../../app/fonts.ts';
import { PILL_TEXT } from './styles';

export function logoPill(tone: string, icon: unknown, label: StrInput) {
  return (
    <Container data-testid="spark-trigger-pill" class={tone}>
      <Row class="gap-1.5 items-center">
        {icon}
        <Text
          data-testid="spark-trigger-pill-label"
          style={{ fontFamily: geist }}
          class={PILL_TEXT}
        >
          {label}
        </Text>
      </Row>
    </Container>
  );
}

export function springPill(when: BoolExpr, child: unknown) {
  return (
    <Motion
      when={when}
      unmountOnExit
      initial={{ opacity: 0, scale: 0.88, x: -8 }}
      animate={{ opacity: 1, scale: 1, x: 0 }}
      exit={{ opacity: 0, scale: 0.92 }}
      transition={springs.snappy}
    >
      {child}
    </Motion>
  );
}
