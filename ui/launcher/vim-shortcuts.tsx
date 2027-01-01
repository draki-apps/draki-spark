import {
  type BoolExpr,
  batch,
  focus,
  snapToEnd,
  useShortcut,
} from '@draki/core';
import { actions, model } from '../../app/.draki/page.gen';

export function useVimNormalShortcuts(
  normalModeActive: BoolExpr,
  cheatToggle: BoolExpr,
) {
  const dirPreviewLeap = normalModeActive
    .and(model.preview_open)
    .and(model.preview_kind.eq('directory'));

  useShortcut(
    'I',
    batch(actions.enterInsert, focus('spark-query'), snapToEnd('spark-query')),
    { allowInInput: true, when: normalModeActive },
  );
  useShortcut(
    '/',
    batch(actions.enterInsert, focus('spark-query'), snapToEnd('spark-query')),
    { allowInInput: true, when: normalModeActive },
  );
  useShortcut('1', actions.jumpVisibleDigit(1), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('2', actions.jumpVisibleDigit(2), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('3', actions.jumpVisibleDigit(3), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('4', actions.jumpVisibleDigit(4), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('5', actions.jumpVisibleDigit(5), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('6', actions.jumpVisibleDigit(6), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('7', actions.jumpVisibleDigit(7), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('8', actions.jumpVisibleDigit(8), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('9', actions.jumpVisibleDigit(9), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Q', actions.jumpPreviewEntry(0), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('W', actions.jumpPreviewEntry(1), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('E', actions.jumpPreviewEntry(2), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('R', actions.jumpPreviewEntry(3), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('T', actions.jumpPreviewEntry(4), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('U', actions.jumpPreviewEntry(5), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('O', actions.jumpPreviewEntry(6), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('P', actions.jumpPreviewEntry(7), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('Z', actions.jumpPreviewEntry(8), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('X', actions.jumpPreviewEntry(9), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('C', actions.jumpPreviewEntry(10), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('V', actions.jumpPreviewEntry(11), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('A', actions.activateLeapAction(0), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('S', actions.activateLeapAction(1), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('D', actions.activateLeapAction(2), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('F', actions.activateLeapAction(3), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('G', actions.activateLeapAction(4), {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('J', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('K', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('H', actions.collapsePreviewOrParent, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('L', actions.expandPreviewOrDrill, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('0', actions.jumpFirst, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Shift+G', actions.jumpLast, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+F', actions.pageDown, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+B', actions.pageUp, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+D', actions.halfPageDown, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+U', actions.halfPageUp, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+O', actions.jumpBack, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Ctrl+I', actions.jumpForward, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Space', actions.vimSpace, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Y', actions.yankSelected, {
    allowInInput: true,
    when: normalModeActive,
  });
  useShortcut('Shift+J', actions.scrollPreviewDown, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('Shift+K', actions.scrollPreviewUp, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('Alt+ArrowDown', actions.scrollPreviewDown, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('Alt+ArrowUp', actions.scrollPreviewUp, {
    allowInInput: true,
    repeat: true,
    when: normalModeActive,
  });
  useShortcut('Shift+/', actions.toggleCheatsheet, {
    allowInInput: true,
    when: cheatToggle,
  });
}
