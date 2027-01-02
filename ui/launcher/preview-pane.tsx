import { type BoolExpr, Column, Container, Image, Row, Text } from '@draki/core';
import { GpuiMarkdown } from '@draki/gpui-core';
import { KitBadge, KitButton, KitDivider } from '@draki/gpui-kit';
import { XIcon } from '@phosphor-icons/react/ssr';
import { actions, model } from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { type SparkI18nHandle, useSparkI18n } from '../../app/i18n.ts';
import { fileTypeIcon } from './icons';
import { GrepPreviewBody } from './preview-grep';
import { backgroundScroll } from './scrolls';
import { HINT, MUTED_ICON, PREVIEW_ROW_CLS } from './styles';

const SANS = { fontFamily: geist };
const MONO = { fontFamily: geistMono };
const INK = 'text-[#0d0e10] dark:text-[#f2f3f5]';
const SUB = 'text-[#5a5c60] dark:text-[#97989b]';
const DETAIL_CARD =
  'w-full px-3 py-2.5 rounded-xl bg-white/45 dark:bg-white/[0.03] border border-[#151618]/8 dark:border-white/8';
const CODE_CARD =
  'w-full px-3 py-2.5 rounded-xl bg-[#101215]/[0.05] dark:bg-white/[0.045] border border-[#151618]/10 dark:border-white/10';
const STAT_CHIP =
  'px-2 py-0.5 rounded-md bg-[#101215]/[0.05] dark:bg-white/[0.06] border border-[#151618]/8 dark:border-white/10';

function renderPreviewHeader(t: SparkI18nHandle['t']) {
  return (
    <Container class="w-full px-3.5 py-2.5">
      <Row class="w-full gap-2 items-center">
        {fileTypeIcon(model.preview_icon_category, 'size-4 shrink-0')}
        <Column class="flex-1 min-w-0 gap-0">
          <Text style={SANS} class={`text-[13px] font-semibold truncate ${INK}`}>
            {model.preview_name.isEmpty().select(t('preview.title'), model.preview_name)}
          </Text>
          <Text style={SANS} class={`${HINT} truncate`}>
            {model.preview_loading.select(t('preview.loading'), model.preview_summary)}
          </Text>
        </Column>
        {model.can_quick_look.branch(
          <KitButton
            variant="ghost"
            data-testid="spark-quicklook-btn"
            className="shrink-0 px-1.5 py-0.5 rounded-full"
            onClick={actions.runCommand('quick-look')}
          >
            <Text style={SANS} class="text-[10px] font-semibold text-[#005cd4] dark:text-[#8ec4ff]">
              {t('preview.quickLook')}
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
                <Text style={SANS} class={`text-[12px] font-medium whitespace-nowrap ${INK}`}>‹</Text>
              </KitButton>
              <Text style={SANS} class={`shrink-0 text-[10px] font-medium ${SUB}`}>
                {t('preview.pageOf', { page: model.preview_page, total: model.preview_page_count })}
              </Text>
              <KitButton
                variant="ghost"
                data-testid="spark-preview-next"
                className="shrink-0 px-1.5 py-0.5"
                onClick={actions.stepPreviewPage(1)}
              >
                <Text style={SANS} class={`text-[12px] font-medium whitespace-nowrap ${INK}`}>›</Text>
              </KitButton>
            </Row>,
          )}
        {model.preview_language.isEmpty().not().branch(
          <KitBadge variant="accent" className="shrink-0 px-2 py-0.5 text-[10px]">
            {model.preview_language}
          </KitBadge>,
        )}
        <KitButton
          variant="ghost"
          data-testid="spark-preview-close-btn"
          className="shrink-0 p-1 rounded-md"
          onClick={actions.runCommand('close-preview')}
        >
          <XIcon className={`size-3.5 ${MUTED_ICON}`} />
        </KitButton>
      </Row>
    </Container>
  );
}

function renderDirBody(t: SparkI18nHandle['t']) {
  return model.preview_entries.isEmpty().branch(
    <Column class="w-full px-4 py-6">
      <Text style={SANS} class={HINT}>{t('preview.emptyDirectory')}</Text>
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
              {model.vim_mode.and(model.vim_normal).and(entry.leap_key.isEmpty().not()).branch(
                <Container
                  data-testid="spark-preview-leap"
                  class="w-4 h-4 shrink-0 rounded-md bg-[#0f766e] border border-[#14b8a6] items-center content-center"
                >
                  <Text data-testid="spark-preview-leap-key" style={MONO} class="text-[10px] font-bold text-white">
                    {entry.leap_key}
                  </Text>
                </Container>,
              )}
              {fileTypeIcon(entry.icon_category, 'size-3.5 shrink-0')}
              <Text
                data-testid="spark-preview-entry"
                style={SANS}
                class={`flex-1 min-w-0 truncate text-[12px] font-medium ${INK}`}
              >
                {entry.name}
              </Text>
              <Text style={MONO} class={`shrink-0 text-[11px] ${SUB}`}>{entry.meta}</Text>
            </Row>
          </KitButton>
        ),
        { key: entry => entry.path },
      )}
    </Column>,
  );
}

function renderArchiveBody(t: SparkI18nHandle['t']) {
  return (
    <Column class="w-full px-2.5 py-2 gap-0.5">
      {model.preview_entries.isEmpty().branch(
        <Text style={SANS} class={HINT}>{t('preview.emptyArchive')}</Text>,
        model.preview_entries.each(
          entry => (
            <Container class="w-full px-2 py-1.5 rounded-lg">
              <Row class="w-full gap-2 items-center">
                {fileTypeIcon(entry.icon_category, 'size-3.5 shrink-0')}
                <Text style={SANS} class={`flex-1 min-w-0 truncate text-[12px] font-medium ${INK}`}>
                  {entry.name}
                </Text>
                <Text style={MONO} class={`shrink-0 text-[11px] ${SUB}`}>{entry.meta}</Text>
              </Row>
            </Container>
          ),
          { key: entry => entry.path },
        ),
      )}
    </Column>
  );
}

function renderRichDetailBody() {
  const stats = model.preview_entries.filter(entry => entry.is_dir);
  const metas = model.preview_entries.filter(entry => entry.is_dir.not());
  return (
    <Column data-testid="spark-rich-text-preview" class="w-full px-3.5 py-3 gap-2.5">
      {stats.isEmpty().not().branch(
        <Row data-testid="spark-preview-stats-bar" class="w-full gap-1.5 flex-wrap items-center">
          {stats.each(
            stat => (
              <Container class={STAT_CHIP}>
                <Row class="gap-1 items-center">
                  <Text style={MONO} class={`text-[10.5px] font-semibold ${INK}`}>{stat.meta}</Text>
                  <Text style={SANS} class={`text-[10px] ${SUB}`}>{stat.name}</Text>
                </Row>
              </Container>
            ),
            { key: stat => stat.path },
          )}
        </Row>,
      )}
      {metas.isEmpty().not().branch(
        <Container data-testid="spark-preview-meta-list" class={DETAIL_CARD}>
          <Column class="w-full gap-1">
            {metas.each(
              meta => (
                <Row class="w-full gap-2 items-start">
                  <Text style={SANS} class={`w-[64px] shrink-0 text-[10.5px] font-medium ${SUB}`}>
                    {meta.name}
                  </Text>
                  <Text style={MONO} class={`flex-1 min-w-0 text-[11px] ${INK}`}>{meta.meta}</Text>
                </Row>
              ),
              { key: meta => meta.path },
            )}
          </Column>
        </Container>,
      )}
      {model.preview_kind.eq('detail-markdown').branch(
        <Container data-testid="spark-preview-detail-markdown" class={DETAIL_CARD}>
          <GpuiMarkdown
            id="spark-detail-md-preview"
            data-testid="spark-detail-md-preview"
            source={model.preview_markdown}
            selectable
            class={`w-full text-[12px] ${INK}`}
          />
        </Container>,
        model.preview_kind.eq('detail-code').branch(
          <Container data-testid="spark-preview-detail-code" class={CODE_CARD}>
            <Text data-testid="spark-preview-detail-body" style={MONO} class={`w-full text-[11.5px] ${INK}`}>
              {model.preview_markdown}
            </Text>
          </Container>,
          <Container data-testid="spark-preview-detail-text" class={DETAIL_CARD}>
            <Text data-testid="spark-preview-detail-body" style={SANS} class={`w-full text-[12.5px] ${INK}`}>
              {model.preview_markdown}
            </Text>
          </Container>,
        ),
      )}
    </Column>
  );
}

function renderMediaOrCodeBody(showRichPreview: BoolExpr, t: SparkI18nHandle['t']) {
  return showRichPreview.branch(
    <Column class="w-full px-4 py-3 gap-2">
      <Container data-testid="spark-preview-image" class="w-full overflow-hidden rounded-xl">
        <Image filePath={model.preview_image_path} contentFit="contain" className="w-full h-[260px]" />
      </Container>
      <Row class="gap-1.5 items-center">
        {model.preview_width.gt(0).and(model.preview_height.gt(0)).branch(
          <KitBadge variant="outline" className="px-2 py-0.5 text-[10px]">
            {model.preview_width}{' ×'} {model.preview_height}
          </KitBadge>,
        )}
        {model.preview_duration_label.isEmpty().not().branch(
          <KitBadge variant="outline" className="px-2 py-0.5 text-[10px]">
            {model.preview_duration_label}
          </KitBadge>,
        )}
      </Row>
      {model.preview_markdown.isEmpty().not().branch(
        <GpuiMarkdown
          id="spark-preview-ocr"
          data-testid="spark-preview-ocr"
          source={model.preview_markdown}
          selectable
          class={`w-full text-[12px] ${INK}`}
        />,
      )}
    </Column>,
    model.preview_markdown.isEmpty().not().branch(
      <Container class="w-full px-4 py-3">
        <GpuiMarkdown
          id="spark-code-preview"
          data-testid="spark-code-preview"
          source={model.preview_markdown}
          selectable
          class={`w-full text-[12px] ${INK}`}
        />
      </Container>,
      <Column class="w-full px-4 py-6 gap-1.5">
        <Text style={SANS} class={`text-[13px] font-medium ${INK}`}>
          {model.preview_summary.isEmpty().select(t('preview.noTextPreview'), model.preview_summary)}
        </Text>
        <Text style={MONO} class={HINT}>{model.preview_path}</Text>
      </Column>,
    ),
  );
}

export function PreviewPane({
  backgroundScrollEnabled,
  showRichPreview,
}: {
  backgroundScrollEnabled: BoolExpr;
  showRichPreview: BoolExpr;
}) {
  const { t } = useSparkI18n();
  const isDetail = model.preview_kind
    .eq('detail-text')
    .or(model.preview_kind.eq('detail-code'))
    .or(model.preview_kind.eq('detail-markdown'));

  return (
    <Row class="w-[448px] shrink-0 h-full gap-0 overflow-hidden">
      <Container class="w-[1px] shrink-0 h-full bg-[#151618]/8 dark:bg-white/10" />
      <Container
        data-testid="spark-preview-pane"
        class="flex-1 min-w-0 h-full overflow-hidden bg-white/24 dark:bg-white/[0.025]"
      >
        <Column class="w-full h-full">
          {renderPreviewHeader(t)}
          <KitDivider />
          {backgroundScroll(backgroundScrollEnabled, 'spark-preview-body', 'w-full h-full', () =>
            model.preview_kind.eq('directory').branch(
              renderDirBody(t),
              model.preview_kind.eq('grep').branch(
                <GrepPreviewBody />,
                model.preview_kind.eq('archive').branch(
                  renderArchiveBody(t),
                  isDetail.branch(renderRichDetailBody(), renderMediaOrCodeBody(showRichPreview, t)),
                ),
              ),
            ),
          )}
          {model.preview_kind.eq('archive').branch(
            <Container class="w-full px-4 py-1.5 border-t border-[#151618]/8 dark:border-white/10">
              <Text style={SANS} class={`text-[11px] font-medium ${SUB}`}>{model.preview_summary}</Text>
            </Container>,
          )}
          {model.preview_truncated.branch(
            <Container class="w-full px-4 py-1.5 bg-[#006cec]/8 dark:bg-[#1e89fd]/12">
              <Text style={SANS} class="text-[10px] font-medium text-[#005cd4] dark:text-[#8ec4ff]">
                {t('preview.truncated')}
              </Text>
            </Container>,
          )}
        </Column>
      </Container>
    </Row>
  );
}
