import {
  type BoolExpr,
  Button,
  batch,
  Column,
  Container,
  type NumExpr,
  Row,
  Spacer,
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

export function footerHint(label: StrInput, hint: string) {
  return (
    <Row class="gap-1 items-center">
      <Container class={KBD_CHIP}>
        <Text style={{ fontFamily: geistMono }} class={KBD_TEXT}>
          {hint}
        </Text>
      </Container>
      <Text style={{ fontFamily: geist }} class={HINT}>
        {label}
      </Text>
    </Row>
  );
}

export function inlineControl(item: DisplayItemExpr) {
  return item.control_kind.eq('toggle').branch(
    <Container
      data-testid="spark-inline-toggle"
      class="items-center content-center"
    >
      <Switch
        checked={item.control_checked}
        onToggle={actions.activateControl(item.id, '')}
      />
    </Container>,
    <Row class="gap-1 items-center">
      {item.control_options.each(
        choice => (
          <Button
            data-testid="spark-inline-choice"
            data-active={choice.value.eq(item.control_value)}
            class="px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10 data-[active]:bg-[#006cec]/16 data-[active]:border-[#006cec]/40"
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
  const body = (
    <Row class={rowClass}>
      {resultIconWithLeap(
        item.icon_key,
        item.icon_path,
        item.icon_category,
        item.swatch,
        idx,
      )}
      <Column class="w-full gap-0 overflow-hidden">
        <Text
          data-testid="spark-result-title"
          style={{ fontFamily: geist }}
          data-active={model.selected_index.eq(idx)}
          class={`${titleClass} whitespace-nowrap`}
        >
          {item.title}
        </Text>
        <Text style={{ fontFamily: geist }} class={`${HINT} whitespace-nowrap`}>
          {item.subtitle}
        </Text>
      </Column>
      <Spacer />
      {resultTrailing(item.badge, model.selected_index.eq(idx))}
    </Row>
  );
  return item.control_kind.isEmpty().branch(
    <KitButton
      variant="ghost"
      data-active={model.selected_index.eq(idx)}
      className={ROW_CLS}
      onClick={batch(actions.selectIndex(idx), actions.activateSelected)}
    >
      {body}
    </KitButton>,
    <Row class="w-full gap-1 items-center">
      <KitButton
        variant="ghost"
        data-active={model.selected_index.eq(idx)}
        className={ROW_CLS}
        onClick={actions.selectIndex(idx)}
      >
        {body}
      </KitButton>
      {inlineControl(item)}
    </Row>,
  );
}

export function resultTrailing(badge: StrExpr, selected: BoolExpr) {
  return badge
    .isEmpty()
    .not()
    .branch(
      <KitBadge variant="glass" className="px-2 py-0.5 text-[10px]">
        {badge}
      </KitBadge>,
      selected.branch(
        <ArrowRightIcon className="size-3.5 text-[#005cd4] dark:text-[#8ec4ff]" />,
        <Container class="w-0 h-0" />,
      ),
    );
}
