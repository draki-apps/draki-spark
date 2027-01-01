import {
  type BoolExpr,
  Button,
  Column,
  Container,
  Row,
  Spacer,
  Text,
} from '@draki/core';
import { GlassStatusBar, KitDivider } from '@draki/gpui-kit';
import { Motion, springs } from '@draki/motion';
import { CaretRightIcon, FolderOpenIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist } from '../../app/fonts.ts';
import { secondaryChip } from './glyphs';
import { PreviewPane } from './preview-pane';
import { footerHint, resultRow } from './rows';
import { resultsScroll } from './scrolls';
import { HINT } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function LauncherResults({
  tx,
  i18n,
  backgroundScrollEnabled,
  showSplitPreview,
  showRichPreview,
}: {
  tx: Tx;
  i18n: { t: (key: string) => unknown };
  backgroundScrollEnabled: BoolExpr;
  showSplitPreview: BoolExpr;
  showRichPreview: BoolExpr;
}) {
  return (
    <>
      {model.items.isEmpty().branch(
        <Column class="w-full h-full px-6 py-10 gap-2">
          <Text
            style={{ fontFamily: geist }}
            class="text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
          >
            {model.query
              .isEmpty()
              .and(model.searching.not())
              .select(
                i18n.t('settings.product'),
                model.searching.select(
                  tx('Searching…', '正在搜索…'),
                  tx('No matching results', '没有匹配结果'),
                ),
              )}
          </Text>
          <Text style={{ fontFamily: geist }} class={HINT}>
            {model.query
              .isEmpty()
              .select(
                tx(
                  'Search apps, files, math, or type gg · ddg · gpt · gh · cb · /',
                  '搜索应用、文件、数学，或输入 gg · ddg · gpt · gh · cb · /',
                ),
                tx(
                  'Try gg, ddg, gpt, gh, em, dev, tr, cb, or /',
                  '试试 gg、ddg、gpt、gh、em、dev、tr、cb 或 /',
                ),
              )}
          </Text>
        </Column>,
        <Row class="w-full h-full gap-0 overflow-hidden">
          {showSplitPreview.branch(
            <Container class="w-[332px] h-full overflow-hidden">
              {resultsScroll(backgroundScrollEnabled, () =>
                model.items.each(
                  (item, idx) =>
                    resultRow(
                      item,
                      idx,
                      'w-full gap-2.5 items-center overflow-hidden',
                      'text-[13px] font-medium text-[#0d0e10] dark:text-[#f2f3f5] data-[active]:text-[#005cd4] dark:data-[active]:text-[#8ec4ff]',
                    ),
                  { key: item => item.id },
                ),
              )}
            </Container>,
            <Container class="w-full h-full overflow-hidden">
              {resultsScroll(backgroundScrollEnabled, () =>
                model.items.each(
                  (item, idx) =>
                    resultRow(
                      item,
                      idx,
                      'w-full gap-3 items-center overflow-hidden',
                      'text-[14px] font-medium text-[#0d0e10] dark:text-[#f2f3f5] data-[active]:text-[#005cd4] dark:data-[active]:text-[#8ec4ff]',
                    ),
                  { key: item => item.id },
                ),
              )}
            </Container>,
          )}

          {showSplitPreview.branch(
            <PreviewPane
              backgroundScrollEnabled={backgroundScrollEnabled}
              showRichPreview={showRichPreview}
            />,
          )}
        </Row>,
      )}

      <Motion
        when={model.selected_path.isEmpty().not()}
        unmountOnExit
        initial={{ opacity: 0, y: 6 }}
        animate={{ opacity: 1, y: 0 }}
        exit={{ opacity: 0, y: 4 }}
        transition={springs.snappy}
      >
        <Container data-testid="spark-path-bar" class="w-full px-3 py-1">
          <Row class="w-full gap-1.5 items-center overflow-hidden">
            <FolderOpenIcon className="size-3.5 text-[#c46a00] dark:text-[#f5a756]" />
            <Row class="gap-0.5 items-center overflow-hidden">
              {model.path_breadcrumbs.each(
                (seg, idx) => (
                  <Row class="gap-0.5 items-center">
                    {idx
                      .gt(0)
                      .branch(
                        <CaretRightIcon className="size-3 text-[#8b8e95] dark:text-[#6f737b]" />,
                      )}
                    {seg.path.isEmpty().branch(
                      <Container class="px-1">
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[11px] font-medium text-[#8b8e95] dark:text-[#6f737b]"
                        >
                          {seg.label}
                        </Text>
                      </Container>,
                      <Button
                        data-testid="spark-path-crumb"
                        class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/6 dark:hover:bg-white/10"
                        onClick={actions.openBreadcrumbPath(seg.path)}
                      >
                        <Text
                          style={{ fontFamily: geist }}
                          class="text-[11px] font-medium text-[#3f4248] dark:text-[#c7cad1]"
                        >
                          {seg.label}
                        </Text>
                      </Button>,
                    )}
                  </Row>
                ),
                { key: seg => seg.label.concat(seg.path) },
              )}
            </Row>
          </Row>
        </Container>
      </Motion>

      <KitDivider />
      <GlassStatusBar className="px-4 py-2">
        <Container class="overflow-hidden">
          {model.status_toast.isEmpty().branch(
            model.searching.branch(
              <Text style={{ fontFamily: geist }} class={HINT}>
                Searching…
              </Text>,
              model.items.isEmpty().branch(
                <Text style={{ fontFamily: geist }} class={HINT}>
                  Search apps, files, or gg · ddg · /
                </Text>,
                <Text style={{ fontFamily: geist }} class={HINT}>
                  {model.items.len()} results
                </Text>,
              ),
            ),
            <Text
              data-testid="spark-status"
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium text-[#0d0e10] dark:text-[#e4e6eb]"
            >
              {model.status_toast}
            </Text>,
          )}
        </Container>
        <Spacer />
        <Row class="gap-1.5 items-center">
          <Button
            data-testid="spark-actions-pill"
            class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
            onClick={actions.openActionDrawer}
          >
            {footerHint(tx('Actions', '操作'), '⌘K')}
          </Button>
          {model.selected_actions.each(
            (action, idx) =>
              idx
                .eq(0)
                .branch(
                  secondaryChip(
                    action,
                    'spark-secondary-1',
                    '⌥1',
                    actions.activateSecondary(0),
                  ),
                  idx
                    .eq(1)
                    .branch(
                      secondaryChip(
                        action,
                        'spark-secondary-2',
                        '⌥2',
                        actions.activateSecondary(1),
                      ),
                      idx
                        .eq(2)
                        .branch(
                          secondaryChip(
                            action,
                            'spark-secondary-3',
                            '⌥3',
                            actions.activateSecondary(2),
                          ),
                          idx
                            .eq(3)
                            .branch(
                              secondaryChip(
                                action,
                                'spark-secondary-4',
                                '⌥4',
                                actions.activateSecondary(3),
                              ),
                              secondaryChip(
                                action,
                                'spark-secondary-5',
                                '⌥5',
                                actions.activateSecondary(4),
                              ),
                            ),
                        ),
                    ),
                ),
            { key: action => action.id.concat(action.letter) },
          )}
          {model.selected_can_preview.and(model.can_preview_right).branch(
            <Button
              data-testid="spark-preview-btn"
              class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
              onClick={actions.previewSelected}
            >
              {footerHint(tx('Preview', '预览'), '→')}
            </Button>,
          )}
          {model.can_drill_right
            .and(model.selected_path.isEmpty().not())
            .and(
              model.selected_kind
                .eq('folder')
                .or(model.selected_kind.eq('directory')),
            )
            .branch(
              <Button
                data-testid="spark-browse-btn"
                class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
                onClick={actions.drillIntoSelected}
              >
                {footerHint(tx('Browse', '浏览'), '→')}
              </Button>,
            )}
          {model.can_drill_right.and(model.selected_path.isEmpty()).branch(
            <Button
              data-testid="spark-drill-btn"
              class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
              onClick={actions.drillIntoSelected}
            >
              {footerHint(tx('Drill', '进入'), '→')}
            </Button>,
          )}
          {model.selected_can_preview
            .and(model.preview_open)
            .and(model.can_preview_right.not())
            .and(model.trigger_kind.eq('files').not())
            .and(model.selected_kind.eq('file'))
            .branch(
              <Button
                data-testid="spark-close-preview-btn"
                class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
                onClick={actions.stepBack}
              >
                {footerHint(tx('Close', '关闭'), '←')}
              </Button>,
            )}
          {model.selected_primary_label.isEmpty().branch(
            <Button
              data-testid="spark-status-settings"
              class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
              onClick={actions.openSettings}
            >
              {footerHint(tx('Settings', '设置'), '⌘,')}
            </Button>,
          )}
        </Row>
      </GlassStatusBar>
    </>
  );
}
