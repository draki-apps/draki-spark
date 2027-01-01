import { Container, Row, type StrInput, Text } from '@draki/core';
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
