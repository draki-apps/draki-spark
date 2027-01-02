import {
  type BoolExpr,
  Button,
  batch,
  Column,
  Container,
  focus,
  Row,
  Text,
} from '@draki/core';
import { GlassStatusBar, KitDivider } from '@draki/gpui-kit';
import { Motion, springs } from '@draki/motion';
import { CaretRightIcon, FolderOpenIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist } from '../../app/fonts.ts';
import { useSparkI18n } from '../../app/i18n.ts';
import { secondaryChip } from './glyphs';
import { PreviewPane } from './preview-pane';
import { footerHint, osCmdOrCtrl, resultRow } from './rows';
import { resultsScroll } from './scrolls';
import { HINT } from './styles';

export function LauncherResults({
  backgroundScrollEnabled,
  showSplitPreview,
  showRichPreview,
}: {
  backgroundScrollEnabled: BoolExpr;
  showSplitPreview: BoolExpr;
  showRichPreview: BoolExpr;
}) {
  const { t } = useSparkI18n();
  const rightNavHint = model.query_input
    .isEmpty()
    .select('→', osCmdOrCtrl('→'));
  const leftNavHint = model.query_input.isEmpty().select('←', osCmdOrCtrl('←'));
  return (
    <>
      {model.items.isEmpty().branch(
        <Column class="w-full flex-1 min-h-0 px-6 py-10 gap-2">
          <Text
            style={{ fontFamily: geist }}
            class="text-[15px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5]"
          >
            {model.query
              .isEmpty()
              .and(model.searching.not())
              .select(
                t('settings.product'),
                model.searching.select(
                  t('shell.searching'),
                  t('shell.noMatchingResults'),
                ),
              )}
          </Text>
          <Text style={{ fontFamily: geist }} class={HINT}>
            {model.query
              .isEmpty()
              .select(t('shell.emptyQueryHint'), t('shell.tryTriggersHint'))}
          </Text>
        </Column>,
        <Row class="w-full flex-1 min-h-0 gap-0 overflow-hidden">
          <Container class="flex-1 min-w-0 h-full overflow-hidden">
            {resultsScroll(backgroundScrollEnabled, () =>
              model.items.each(
                (item, idx) =>
                  resultRow(
                    item,
                    idx,
                    'w-full gap-2.5 items-center',
                    'text-[13.5px] font-medium text-[#0d0e10] dark:text-[#f2f3f5] data-[active]:text-[#005cd4] dark:data-[active]:text-[#8ec4ff]',
                  ),
                { key: item => item.id },
              ),
            )}
          </Container>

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
            <FolderOpenIcon className="size-3.5 shrink-0 text-[#c46a00] dark:text-[#f5a756]" />
            <Row class="flex-1 min-w-0 gap-0.5 items-center overflow-hidden">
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
        <Container class="flex-1 min-w-0 overflow-hidden">
          {model.status_toast.isEmpty().branch(
            model.searching.branch(
              <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                {t('shell.searching')}
              </Text>,
              model.items.isEmpty().branch(
                <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                  {t('shell.emptyHint')}
                </Text>,
                <Text style={{ fontFamily: geist }} class={`${HINT} truncate`}>
                  {t('shell.resultsCount', { count: model.items.len() })}
                </Text>,
              ),
            ),
            <Text
              data-testid="spark-status"
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium truncate text-[#0d0e10] dark:text-[#e4e6eb]"
            >
              {model.status_toast}
            </Text>,
          )}
        </Container>
        <Row class="shrink-0 gap-1.5 items-center">
          {model.show_action_drawer.branch(
            <Button
              data-testid="spark-actions-pill"
              class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
              onClick={batch(
                actions.drawerMode('close'),
                focus('spark-query'),
              )}
            >
              {footerHint(t('shell.footer.actions'), osCmdOrCtrl('K'))}
            </Button>,
            <Button
              data-testid="spark-actions-pill"
              class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
              onClick={batch(
                actions.drawerMode('open'),
                focus('spark-drawer-query'),
              )}
            >
              {footerHint(t('shell.footer.actions'), osCmdOrCtrl('K'))}
            </Button>,
          )}
          {model.selected_actions.each(
            (action, idx) =>
              secondaryChip(action, idx, actions.activateSecondary(idx)),
            { key: action => action.id.concat(action.letter) },
          )}
          {model.selected_can_preview.and(model.can_preview_right).branch(
            <Button
              data-testid="spark-preview-btn"
              class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
              onClick={actions.previewSelected}
            >
              {footerHint(t('shell.footer.preview'), rightNavHint)}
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
                {footerHint(t('shell.footer.browse'), rightNavHint)}
              </Button>,
            )}
          {model.can_drill_right.and(model.selected_path.isEmpty()).branch(
            <Button
              data-testid="spark-drill-btn"
              class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
              onClick={actions.drillIntoSelected}
            >
              {footerHint(t('shell.footer.drill'), rightNavHint)}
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
                {footerHint(t('shell.footer.close'), leftNavHint)}
              </Button>,
            )}
          {model.selected_primary_label.isEmpty().branch(
            <Button
              data-testid="spark-status-settings"
              class="px-1 py-0.5 rounded-md bg-transparent hover:bg-[#101213]/5 dark:hover:bg-white/8"
              onClick={actions.runCommand('settings')}
            >
              {footerHint(t('shell.footer.settings'), osCmdOrCtrl(','))}
            </Button>,
          )}
        </Row>
      </GlassStatusBar>
    </>
  );
}
