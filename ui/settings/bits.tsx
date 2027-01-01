import { type BoolExpr, Button, type EventHandler, Text } from '@draki/core';
import { geist, geistMono } from '../../app/fonts.ts';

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
