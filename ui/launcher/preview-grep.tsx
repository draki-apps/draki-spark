import { Column, Container, Row, Text } from '@draki/core';
import { model } from '../../app/.draki/page.gen';
import { geistMono } from '../../app/fonts.ts';

export function GrepPreviewBody() {
  return (
    <Column data-testid="spark-grep-preview" class="w-full py-2 gap-0">
      {model.preview_grep_lines.each(
        line => (
          <Container
            data-active={line.is_match}
            class="w-full px-2.5 py-0.5 border-l-2 border-transparent data-[active]:bg-[#f59e0b]/16 data-[active]:border-[#f59e0b]"
          >
            <Row class="w-full gap-1.5 items-center overflow-hidden">
              <Text
                style={{ fontFamily: geistMono }}
                data-active={line.is_match}
                class="w-7 shrink-0 text-[10.5px] font-medium whitespace-nowrap text-[#8b8e95] dark:text-[#6f737b] data-[active]:text-[#b45309] dark:data-[active]:text-[#fbbf24]"
              >
                {line.line_no}
              </Text>
              <Row class="flex-1 min-w-0 gap-0 items-center overflow-hidden">
                {line.before
                  .isEmpty()
                  .not()
                  .branch(
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] whitespace-nowrap text-[#3f4248] dark:text-[#c7cad1]"
                    >
                      {line.before}
                    </Text>,
                  )}
                {line.matched
                  .isEmpty()
                  .not()
                  .branch(
                    <Container
                      data-testid="spark-grep-highlight"
                      class="px-0.5 rounded-[3px] bg-[#fde047]/80 dark:bg-[#f59e0b]/40"
                    >
                      <Text
                        data-testid="spark-grep-highlight-text"
                        style={{ fontFamily: geistMono }}
                        class="text-[11px] font-semibold whitespace-nowrap text-[#1c1403] dark:text-[#fef3c7]"
                      >
                        {line.matched}
                      </Text>
                    </Container>,
                  )}
                {line.after
                  .isEmpty()
                  .not()
                  .branch(
                    <Text
                      style={{ fontFamily: geistMono }}
                      class="text-[11px] whitespace-nowrap text-[#3f4248] dark:text-[#c7cad1]"
                    >
                      {line.after}
                    </Text>,
                  )}
              </Row>
            </Row>
          </Container>
        ),
        { key: line => line.line_no },
      )}
    </Column>
  );
}
