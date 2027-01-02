import {
  type BoolExpr,
  batch,
  focus,
  snapToEnd,
  useShortcut,
  useShortcuts,
} from '@draki/core';
import { actions, model } from '../../app/.draki/page.gen';

export function useVimNormalShortcuts(
  mainLauncherActive: BoolExpr,
  normalModeActive: BoolExpr,
  cheatToggle: BoolExpr,
) {
  const markModeIdle = model.mark_mode.isEmpty();
  const markModeActive = mainLauncherActive
    .and(model.show_action_drawer.not())
    .and(model.show_history_overlay.not())
    .and(model.show_cheatsheet.not())
    .and(markModeIdle.not());
  const markJumpActive = markModeActive.and(model.mark_mode.eq('jump'));
  const nav = normalModeActive
    .and(model.show_action_drawer.not())
    .and(model.show_history_overlay.not())
    .and(markModeIdle);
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
  useShortcut('M', actions.markKey('m'), {
    allowInInput: true,
    when: nav,
  });
  useShortcut("'", actions.markKey("'"), {
    allowInInput: true,
    when: nav,
  });
  useShortcuts(
    {
      A: actions.markKey('a'),
      B: actions.markKey('b'),
      C: actions.markKey('c'),
      D: actions.markKey('d'),
      E: actions.markKey('e'),
      F: actions.markKey('f'),
      G: actions.markKey('g'),
      H: actions.markKey('h'),
      I: actions.markKey('i'),
      J: actions.markKey('j'),
      K: actions.markKey('k'),
      L: actions.markKey('l'),
      M: actions.markKey('m'),
      N: actions.markKey('n'),
      O: actions.markKey('o'),
      P: actions.markKey('p'),
      Q: actions.markKey('q'),
      R: actions.markKey('r'),
      S: actions.markKey('s'),
      T: actions.markKey('t'),
      U: actions.markKey('u'),
      V: actions.markKey('v'),
      W: actions.markKey('w'),
      X: actions.markKey('x'),
      Y: actions.markKey('y'),
      Z: actions.markKey('z'),
    },
    { allowInInput: true, when: markModeActive },
  );
  useShortcut('Enter', actions.markKey('Enter'), {
    allowInInput: true,
    when: markJumpActive,
  });
  useShortcut('Backspace', actions.markKey('Backspace'), {
    allowInInput: true,
    when: markJumpActive,
  });
  useShortcut('Delete', actions.markKey('Delete'), {
    allowInInput: true,
    when: markJumpActive,
  });
  useShortcut('A', actions.activateSecondary(0), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('S', actions.activateSecondary(1), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('D', actions.activateSecondary(2), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('F', actions.activateSecondary(3), {
    allowInInput: true,
    when: nav,
  });
  useShortcut('G', actions.activateSecondary(4), {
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
  useShortcut('H', actions.stepBack, {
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
  useShortcut('Shift+J', actions.runCommand('scroll:64'), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('Shift+K', actions.runCommand('scroll:-64'), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('Alt+ArrowDown', actions.runCommand('scroll:64'), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('Alt+ArrowUp', actions.runCommand('scroll:-64'), {
    allowInInput: true,
    repeat: true,
    when: nav,
  });
  useShortcut('Shift+/', actions.runCommand('cheatsheet'), {
    allowInInput: true,
    when: cheatToggle,
  });
}
