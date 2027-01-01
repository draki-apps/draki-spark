import {
  type BoolExpr,
  Column,
  Container,
  Image,
  Row,
  Text,
} from '@draki/core';
import { GpuiMarkdown } from '@draki/gpui-core';
import { KitBadge, KitButton, KitDivider } from '@draki/gpui-kit';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { fileTypeIcon } from './icons';
import { backgroundScroll } from './scrolls';
import { HINT, PREVIEW_ROW_CLS } from './styles';

export function PreviewPane({
  backgroundScrollEnabled,
  showRichPreview,
}: {
  backgroundScrollEnabled: BoolExpr;
  showRichPreview: BoolExpr;
}) {
  return (
    <Row class="w-[448px] shrink-0 h-full gap-0 overflow-hidden">
      <Container class="w-[1px] shrink-0 h-full bg-[#151618]/8 dark:bg-white/10" />
      <Container
        data-testid="spark-preview-pane"
        class="flex-1 min-w-0 h-full overflow-hidden bg-white/24 dark:bg-white/[0.025]"
      >
        <Column class="w-full h-full">
          <Container class="w-full px-3.5 py-2.5">
            <Row class="w-full gap-2 items-center">
              {fileTypeIcon(model.preview_icon_category, 'size-4 shrink-0')}
              <Column class="flex-1 min-w-0 gap-0">
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[13px] font-semibold truncate text-[#0d0e10] dark:text-[#f2f3f5]"
                >
                  {model.preview_name
                    .isEmpty()
                    .select('Preview', model.preview_name)}
                </Text>
                <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                  {model.preview_loading.select(
                    'Loading preview…',
                    model.preview_summary,
                  )}
                </Text>
              </Column>
              {model.can_quick_look.branch(
                <KitButton
                  variant="ghost"
                  data-testid="spark-quicklook-btn"
                  className="shrink-0 px-1.5 py-0.5 rounded-full"
                  onClick={actions.runCommand('quick-look')}
                >
                  <Text
                    style={{ fontFamily: geist }}
                    class="text-[10px] font-semibold text-[#005cd4] dark:text-[#8ec4ff]"
                  >
                    Quick Look · ⌘Y
                  </Text>
                </KitButton>,
              )}
              {model.preview_kind
                .eq('pdf')
                .and(model.preview_page_count.gt(0))
                .branch(
                  <Row class="shrink-0 gap-0.5 items-center">
                    <KitButton
                      variant="ghost"
                      data-testid="spark-preview-prev"
                      className="shrink-0 px-1.5 py-0.5"
                      onClick={actions.stepPreviewPage(-1)}
                    >
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[12px] font-medium whitespace-nowrap text-[#0d0e10] dark:text-[#f2f3f5]"
                      >
                        ‹
                      </Text>
                    </KitButton>
                    <Text
                      style={{ fontFamily: geist }}
                      class="shrink-0 text-[10px] font-medium text-[#5a5c60] dark:text-[#97989b]"
                    >
                      Page {model.preview_page}
                      {' /'} {model.preview_page_count}
                    </Text>
                    <KitButton
                      variant="ghost"
                      data-testid="spark-preview-next"
                      className="shrink-0 px-1.5 py-0.5"
                      onClick={actions.stepPreviewPage(1)}
                    >
                      <Text
                        style={{ fontFamily: geist }}
                        class="text-[12px] font-medium whitespace-nowrap text-[#0d0e10] dark:text-[#f2f3f5]"
                      >
                        ›
                      </Text>
                    </KitButton>
                  </Row>,
                )}
              {model.preview_language
                .isEmpty()
                .not()
                .branch(
                  <KitBadge
                    variant="accent"
                    className="shrink-0 px-2 py-0.5 text-[10px]"
                  >
                    {model.preview_language}
                  </KitBadge>,
                )}
            </Row>
          </Container>

          <KitDivider />

          {backgroundScroll(
            backgroundScrollEnabled,
            'spark-preview-body',
            'w-full h-full',
            () =>
              model.preview_kind.eq('directory').branch(
                model.preview_entries.isEmpty().branch(
                  <Column class="w-full px-4 py-6">
                    <Text style={{ fontFamily: geist }} class={HINT}>
                      Empty directory
                    </Text>
                  </Column>,
                  <Column class="w-full px-2.5 py-2 gap-0.5">
                    {model.preview_entries.each(
                      entry => (
                        <KitButton
                          variant="ghost"
                          className={PREVIEW_ROW_CLS}
                          onClick={actions.openPreviewEntry(entry.path)}
                        >
                          <Row class="w-full gap-2 items-center">
                            {model.vim_mode
                              .and(model.vim_normal)
                              .and(entry.leap_key.isEmpty().not())
                              .branch(
                                <Container
                                  data-testid="spark-preview-leap"
                                  class="w-4 h-4 shrink-0 rounded-md bg-[#0f766e] border border-[#14b8a6] items-center content-center"
                                >
                                  <Text
                                    style={{ fontFamily: geistMono }}
                                    class="text-[10px] font-bold text-white"
                                  >
                                    {entry.leap_key}
                                  </Text>
                                </Container>,
                              )}
                            {fileTypeIcon(
                              entry.icon_category,
                              'size-3.5 shrink-0',
                            )}
                            <Text
                              style={{ fontFamily: geist }}
                              class="flex-1 min-w-0 truncate text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                            >
                              {entry.name}
                            </Text>
                            <Text
                              style={{
                                fontFamily: geistMono,
                              }}
                              class="shrink-0 text-[11px] text-[#5a5c60] dark:text-[#97989b]"
                            >
                              {entry.meta}
                            </Text>
                          </Row>
                        </KitButton>
                      ),
                      { key: entry => entry.path },
                    )}
                  </Column>,
                ),
                model.preview_kind.eq('grep').branch(
                  <Column
                    data-testid="spark-grep-preview"
                    class="w-full py-2 gap-0"
                  >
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
                  </Column>,
                  model.preview_kind.eq('archive').branch(
                    <Column class="w-full px-2.5 py-2 gap-0.5">
                      {model.preview_entries.isEmpty().branch(
                        <Text style={{ fontFamily: geist }} class={HINT}>
                          Empty archive
                        </Text>,
                        model.preview_entries.each(
                          entry => (
                            <Container class="w-full px-2 py-1.5 rounded-lg">
                              <Row class="w-full gap-2 items-center">
                                {fileTypeIcon(
                                  entry.icon_category,
                                  'size-3.5 shrink-0',
                                )}
                                <Text
                                  style={{ fontFamily: geist }}
                                  class="flex-1 min-w-0 truncate text-[12px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                                >
                                  {entry.name}
                                </Text>
                                <Text
                                  style={{
                                    fontFamily: geistMono,
                                  }}
                                  class="shrink-0 text-[11px] text-[#5a5c60] dark:text-[#97989b]"
                                >
                                  {entry.meta}
                                </Text>
                              </Row>
                            </Container>
                          ),
                          { key: entry => entry.path },
                        ),
                      )}
                    </Column>,
                    showRichPreview.branch(
                      <Column class="w-full px-4 py-3 gap-2">
                        <Container class="w-full overflow-hidden rounded-xl">
                          <Image
                            filePath={model.preview_image_path}
                            contentFit="contain"
                            className="w-full h-[260px]"
                          />
                        </Container>
                        <Row class="gap-1.5 items-center">
                          {model.preview_width
                            .gt(0)
                            .and(model.preview_height.gt(0))
                            .branch(
                              <KitBadge
                                variant="outline"
                                className="px-2 py-0.5 text-[10px]"
                              >
                                {model.preview_width}
                                {' ×'} {model.preview_height}
                              </KitBadge>,
                            )}
                          {model.preview_duration_label
                            .isEmpty()
                            .not()
                            .branch(
                              <KitBadge
                                variant="outline"
                                className="px-2 py-0.5 text-[10px]"
                              >
                                {model.preview_duration_label}
                              </KitBadge>,
                            )}
                        </Row>
                        {model.preview_markdown
                          .isEmpty()
                          .not()
                          .branch(
                            <GpuiMarkdown
                              id="spark-preview-ocr"
                              data-testid="spark-preview-ocr"
                              source={model.preview_markdown}
                              selectable
                              class="w-full text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                            />,
                          )}
                      </Column>,
                      model.preview_markdown
                        .isEmpty()
                        .not()
                        .branch(
                          <Container class="w-full px-4 py-3">
                            <GpuiMarkdown
                              id="spark-code-preview"
                              data-testid="spark-code-preview"
                              source={model.preview_markdown}
                              selectable
                              class="w-full text-[12px] text-[#0d0e10] dark:text-[#f2f3f5]"
                            />
                          </Container>,
                          <Column class="w-full px-4 py-6 gap-1.5">
                            <Text
                              style={{ fontFamily: geist }}
                              class="text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
                            >
                              {model.preview_summary
                                .isEmpty()
                                .select(
                                  'No text preview',
                                  model.preview_summary,
                                )}
                            </Text>
                            <Text
                              style={{ fontFamily: geistMono }}
                              class={HINT}
                            >
                              {model.preview_path}
                            </Text>
                          </Column>,
                        ),
                    ),
                  ),
                ),
              ),
          )}

          {model.preview_kind.eq('archive').branch(
            <Container class="w-full px-4 py-1.5 border-t border-[#151618]/8 dark:border-white/10">
              <Text
                style={{ fontFamily: geist }}
                class="text-[11px] font-medium text-[#5a5c60] dark:text-[#97989b]"
              >
                {model.preview_summary}
              </Text>
            </Container>,
          )}

          {model.preview_truncated.branch(
            <Container class="w-full px-4 py-1.5 bg-[#006cec]/8 dark:bg-[#1e89fd]/12">
              <Text
                style={{ fontFamily: geist }}
                class="text-[10px] font-medium text-[#005cd4] dark:text-[#8ec4ff]"
              >
                Preview truncated · Press Enter to open full item
              </Text>
            </Container>,
          )}
        </Column>
      </Container>
    </Row>
  );
}
