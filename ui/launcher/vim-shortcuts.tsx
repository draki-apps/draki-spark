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
  const nav = normalModeActive.and(model.show_action_drawer.not());
  const dirPreviewLeap = nav
    .and(model.preview_open)
    .and(model.preview_kind.eq('directory'));

  useShortcut(
    'I',
    batch(
      actions.runCommand('insert'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    { allowInInput: true, when: nav },
  );
  useShortcut(
    '/',
    batch(
      actions.runCommand('insert'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    { allowInInput: true, when: nav },
  );
  useShortcut('1', actions.jumpVisibleDigit(1), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('2', actions.jumpVisibleDigit(2), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('3', actions.jumpVisibleDigit(3), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('4', actions.jumpVisibleDigit(4), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('5', actions.jumpVisibleDigit(5), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('6', actions.jumpVisibleDigit(6), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('7', actions.jumpVisibleDigit(7), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('8', actions.jumpVisibleDigit(8), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('9', actions.jumpVisibleDigit(9), {
    allowInInput: true,
    when: nav,
  });
  const queryToggleLeap = nav.and(model.query_toggles.isEmpty().not());
  useShortcut('Q', actions.toggleQueryFlag(0), {
    allowInInput: true,
    when: queryToggleLeap,
  });
  useShortcut('W', actions.toggleQueryFlag(1), {
    allowInInput: true,
    when: queryToggleLeap,
  });
  useShortcut('E', actions.toggleQueryFlag(2), {
    allowInInput: true,
    when: queryToggleLeap,
  });
  useShortcut('R', actions.toggleQueryFlag(3), {
    allowInInput: true,
    when: queryToggleLeap,
  });
  useShortcut('T', actions.jumpPreviewEntry(0), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('U', actions.jumpPreviewEntry(1), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('O', actions.jumpPreviewEntry(2), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('P', actions.jumpPreviewEntry(3), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('Z', actions.jumpPreviewEntry(4), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('X', actions.jumpPreviewEntry(5), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('C', actions.jumpPreviewEntry(6), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('V', actions.jumpPreviewEntry(7), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('B', actions.jumpPreviewEntry(8), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('N', actions.jumpPreviewEntry(9), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('M', actions.jumpPreviewEntry(10), {
    allowInInput: true,
    when: dirPreviewLeap,
  });
  useShortcut('A', actions.activateLeapAction(0), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('S', actions.activateLeapAction(1), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('D', actions.activateLeapAction(2), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('F', actions.activateLeapAction(3), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('G', actions.activateLeapAction(4), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('J', actions.moveBy(1), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('K', actions.moveBy(-1), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('H', actions.collapsePreviewOrParent, {
    allowInInput: true,
    when: nav,
  });
  useShortcut('L', actions.expandPreviewOrDrill, {
    allowInInput: true,
    when: nav,
  });
  useShortcut('0', actions.jumpEdge(false), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Shift+G', actions.jumpEdge(true), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Ctrl+F', actions.pageMove(8), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Ctrl+B', actions.pageMove(-8), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Ctrl+D', actions.pageMove(4), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Ctrl+U', actions.pageMove(-4), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Ctrl+O', actions.jumpHistory(-1), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Ctrl+I', actions.jumpHistory(1), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Space', actions.vimSpace, {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Y', actions.runCommand('yank'), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('Shift+J', actions.scrollPreview(64), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('Shift+K', actions.scrollPreview(-64), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('Alt+ArrowDown', actions.scrollPreview(64), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('Alt+ArrowUp', actions.scrollPreview(-64), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('Shift+/', actions.runCommand('cheatsheet'), {
    allowInInput: true,
    when: cheatToggle,
  });
}
