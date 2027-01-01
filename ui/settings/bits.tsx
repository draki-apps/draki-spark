import {
  type BoolExpr,
  Button,
  type EventHandler,
  Row,
  Text,
} from '@draki/core';
import { QuestionIcon } from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';

export function helpButton(
  testId: string,
  label: unknown,
  onClick: EventHandler,
) {
  return (
    <Button
      data-testid={testId}
      class="shrink-0 px-2.5 py-1 rounded-lg bg-[#eef2f6]/90 hover:bg-[#e2e9ee] dark:bg-white/8 dark:hover:bg-white/14 border border-[#151618]/8 dark:border-white/10"
      onClick={onClick}
    >
      <Row class="gap-1.5 items-center">
        <QuestionIcon className="size-3.5 text-[#0059c5] dark:text-[#60a5fa]" />
        <Text
          style={{ fontFamily: geist }}
          class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
        >
          {label}
        </Text>
      </Row>
    </Button>
  );
}

export function onOffToggle(
  checked: BoolExpr,
  onToggle: EventHandler,
  onId: string,
  offId: string,
) {
  const face = (testId: string, label: string, on: boolean) => (
    <Button
      data-testid={testId}
      data-active={checked}
      class={
        on
          ? 'shrink-0 px-2 py-0.5 rounded-full bg-[#27a453] border border-[#1f8a44]'
          : 'shrink-0 px-2 py-0.5 rounded-full bg-[#e2e9ee] border border-[#151618]/10 dark:bg-white/10 dark:border-white/12'
      }
      onClick={onToggle}
    >
      <Text
        style={{ fontFamily: geist }}
        class={
          on
            ? 'text-[11px] font-semibold text-white'
            : 'text-[11px] font-semibold text-[#3f4248] dark:text-[#d5d7dc]'
        }
      >
        {label}
      </Text>
    </Button>
  );
  return checked.branch(face(onId, 'ON', true), face(offId, 'OFF', false));
}

export function chip(label: string, onClick: EventHandler) {
  return (
    <Button
      class="shrink-0 px-2 py-0.5 rounded-full bg-[#e2e9ee] dark:bg-white/8 border border-[#151618]/8 dark:border-white/10"
      onClick={onClick}
    >
      <Text
        style={{ fontFamily: geistMono }}
        class="text-[10px] text-[#586065] dark:text-[#c7cad1]"
      >
        {label}
      </Text>
    </Button>
  );
}
