import { Button, Column, Container, Row, ScrollArea, Text } from '@draki/core';
import { CaretRightIcon } from '@phosphor-icons/react/dist/ssr/CaretRight';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

export function PreviewPane() {
  return (
    <Container class="w-[453px] h-[412px] bg-black/[0.02] dark:bg-white/[0.02]">
      <Column class="w-full h-full">
        {model.breadcrumbs
          .isEmpty()
          .not()
          .branch(
            <Column class="w-full">
              <Row class="w-full px-4 py-2 items-center gap-1">
                {model.breadcrumbs.each(crumb => (
                  <Row class="items-center gap-1">
                    <Button
                      onClick={actions.openBreadcrumb(crumb.target_query)}
                      class="px-1.5 py-0.5 rounded hover:bg-black/6 dark:hover:bg-white/10"
                    >
                      <Text
                        style={{ fontFamily: geistMono }}
                        class="text-[11px] text-[#374151] dark:text-[#cbd5e1]"
                      >
                        {crumb.label}
                      </Text>
                    </Button>
                    <CaretRightIcon className="size-3 text-[#9ca3af]" />
                  </Row>
                ))}
              </Row>
              <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />
            </Column>,
            <Container />,
          )}

        <Row class="w-full px-4 pt-3.5 pb-2.5 items-center gap-3">
          {model.preview_swatch
            .isEmpty()
            .not()
            .branch(
              <Container
                class="w-9 h-9 rounded-xl border border-black/15 dark:border-white/20"
                style={{ backgroundColor: model.preview_swatch }}
              />,
              <Container />,
            )}
          <Column class="gap-0.5">
            <Text
              style={{ fontFamily: geist }}
              class="text-[13.5px] font-semibold text-[#111318] dark:text-[#f4f5f8]"
            >
              {model.preview_title}
            </Text>
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10.5px] text-[#6b7280] dark:text-[#8c93a6]"
            >
              {model.preview_subtitle}
            </Text>
          </Column>
        </Row>
        <Container class="w-full h-[1px] bg-black/6 dark:bg-white/8" />

        <ScrollArea class="w-full h-[300px] p-4">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[11.5px] text-[#1f2937] dark:text-[#d5dae6]"
          >
            {model.preview_body}
          </Text>
        </ScrollArea>
      </Column>
    </Container>
  );
}
