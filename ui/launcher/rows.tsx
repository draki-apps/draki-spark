import {
  type BoolExpr,
  Button,
  batch,
  Column,
  Container,
  MouseArea,
  type NumExpr,
  Row,
  type StrExpr,
  type StrInput,
  Switch,
  Text,
} from '@draki/core';
import { KitBadge, KitButton } from '@draki/gpui-kit';
import { ArrowRightIcon } from '@phosphor-icons/react/ssr';
import {
  actions,
  type DisplayItemExpr,
  model,
} from '../../app/.draki/page.gen';
import { geist, geistMono } from '../../app/fonts.ts';
import { resultIconWithLeap } from './glyphs';
import { HINT, KBD_CHIP, KBD_TEXT, ROW_CLS } from './styles';

export const IS_MAC = globalThis.process?.platform === 'darwin';
export const OS_ALT_PREFIX = IS_MAC ? '⌥' : 'Alt+';

export function osCmdOrCtrl(key: string): string {
  return IS_MAC ? `⌘${key}` : `Ctrl+${key}`;
}

export function osAlt(key: string): string {
  return `${OS_ALT_PREFIX}${key}`;
}

export function footerHint(label: StrInput, hint: StrInput) {
  return (
    <Row class="shrink-0 gap-1 items-center">
      <Container class={KBD_CHIP}>
        <Text style={{ fontFamily: geistMono }} class={KBD_TEXT}>
          {hint}
        </Text>
      </Container>
      <Text
        data-testid="spark-footer-hint-label"
        style={{ fontFamily: geist }}
        class={`${HINT} whitespace-nowrap`}
      >
        {label}
      </Text>
    </Row>
  );
}

export function inlineControl(item: DisplayItemExpr) {
  return item.control_kind.eq('toggle').branch(
    <Container
      data-testid="spark-inline-toggle"
      class="shrink-0 items-center content-center"
    >
      <Switch
        checked={item.control_checked}
        onToggle={actions.activateControl(item.id, '')}
      />
    </Container>,
    <Row class="shrink-0 gap-1 items-center">
      {item.control_options.each(
        choice => (
          <Button
            data-testid="spark-inline-choice"
            data-active={choice.value.eq(item.control_value)}
            class="shrink-0 px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10 data-[active]:bg-[#006cec]/16 data-[active]:border-[#006cec]/40"
            onClick={actions.activateControl(item.id, choice.value)}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium text-[#0d0e10] dark:text-[#f2f3f5]"
            >
              {choice.label}
            </Text>
          </Button>
        ),
        { key: choice => choice.value },
      )}
    </Row>,
  );
}

export function resultRow(
  item: DisplayItemExpr,
  idx: NumExpr,
  rowClass: string,
  titleClass: string,
) {
  return (
    <Row class="w-full gap-1 items-center">
      <Container class="flex-1 min-w-0">
        <MouseArea
          class="cursor-pointer"
          onClick={batch(actions.selectIndex(idx), actions.previewSelected)}
          onDoubleClick={batch(
            actions.selectIndex(idx),
            actions.activateSelected(true),
          )}
        >
          <Row class="w-full items-center">
            <KitButton
              variant="ghost"
              data-active={model.selected_index.eq(idx)}
              className={ROW_CLS}
            >
              <Row class={rowClass}>
                {resultIconWithLeap(
                  item.icon_key,
                  item.icon_path,
                  item.icon_category,
                  item.swatch,
                  idx,
                )}
                <Column class="flex-1 min-w-0 gap-0">
                  <Text
                    data-testid="spark-result-title"
                    style={{ fontFamily: geist }}
                    data-active={model.selected_index.eq(idx)}
                    class={`${titleClass} truncate data-[active]:font-semibold`}
                  >
                    {item.title}
                  </Text>
                  <Text
                    data-testid="spark-result-subtitle"
                    style={{ fontFamily: geist }}
                    class={`${HINT} truncate`}
                  >
                    {item.subtitle}
                  </Text>
                </Column>
                {resultTrailing(item.badge, model.selected_index.eq(idx))}
              </Row>
            </KitButton>
          </Row>
        </MouseArea>
      </Container>
      {item.control_kind.isEmpty().not().branch(inlineControl(item))}
    </Row>
  );
}

export function resultTrailing(badge: StrExpr, selected: BoolExpr) {
  return badge
    .isEmpty()
    .not()
    .branch(
      <KitBadge variant="glass" className="shrink-0 px-2 py-0.5 text-[10px]">
        <Text data-testid="spark-result-badge" class="text-[10px]">
          {badge}
        </Text>
      </KitBadge>,
      selected.branch(
        <ArrowRightIcon className="size-3.5 shrink-0 text-[#005cd4] dark:text-[#8ec4ff]" />,
      ),
    );
}
