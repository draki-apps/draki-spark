import {
  type BoolExpr,
  batch,
  blur,
  focus,
  focusNext,
  focusPrevious,
  useShortcut,
  useShortcuts,
} from '@draki/core';
import { actions, model } from '../../app/.draki/page.gen';
import { useVimNormalShortcuts } from './vim-shortcuts';

export function useLauncherShortcuts(mainLauncherActive: BoolExpr) {
  useShortcut('Backspace', actions.exitTrigger, {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive
      .and(model.query_input.isEmpty())
      .and(model.trigger_kind.eq('none').not()),
  });
  useShortcut('ArrowDown', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('ArrowUp', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('ArrowRight', actions.previewSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_preview_right),
  });
  useShortcut('ArrowRight', actions.drillIntoSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_drill_right),
  });
  useShortcut('CmdOrCtrl+ArrowRight', actions.previewSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_preview_right),
  });
  useShortcut('CmdOrCtrl+ArrowRight', actions.drillIntoSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_drill_right),
  });
  useShortcut('ArrowLeft', actions.stepBack, {
    allowInInput: true,
    when: mainLauncherActive.and(model.can_step_left),
  });
  useShortcut('Enter', actions.submitSnippetFill, {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Enter', actions.activateSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('CmdOrCtrl+Enter', actions.activateSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('Tab', focusNext(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Shift+Tab', focusPrevious(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Tab', actions.autocompleteSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+1', actions.activateSecondary(0), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+2', actions.activateSecondary(1), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+3', actions.activateSecondary(2), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+4', actions.activateSecondary(3), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+5', actions.activateSecondary(4), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive,
  });
  useShortcuts(
    {
      'Shift+Enter': actions.revealSelectedInFinder,
      'CmdOrCtrl+ArrowLeft': actions.stepBack,
      'CmdOrCtrl+R': actions.revealSelectedInFinder,
      'CmdOrCtrl+Shift+C': actions.copySelectedPath,
      'Alt+Cmd+V': actions.openClipboard,
      'Ctrl+Shift+V': actions.openClipboard,
      'CmdOrCtrl+,': actions.openSettings,
    },
    { allowInInput: true },
  );
  useShortcut('CmdOrCtrl+Shift+B', actions.toggleBufferSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });
  useShortcut('Alt+B', actions.toggleBufferSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });

  const insertVimActive = model.vim_mode
    .and(model.vim_normal.not())
    .and(mainLauncherActive);
  useShortcut('CmdOrCtrl+P', actions.previewSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(insertVimActive.not()),
  });
  const normalModeActive = model.vim_mode
    .and(model.vim_normal)
    .and(mainLauncherActive)
    .and(model.show_cheatsheet.not());
  const cheatToggle = mainLauncherActive
    .and(model.vim_mode)
    .and(model.vim_normal.or(model.show_cheatsheet));
  const enterNormalGuard = model.vim_mode
    .and(model.vim_normal.not())
    .and(mainLauncherActive);
  const otherEscapeGuard = enterNormalGuard.not();

  useShortcut('Escape', batch(actions.handleEscape, blur()), {
    allowInInput: true,
    when: enterNormalGuard,
  });
  useShortcut('Ctrl+[', batch(actions.handleEscape, blur()), {
    allowInInput: true,
    when: enterNormalGuard,
  });
  useShortcut('Escape', batch(actions.handleEscape, focus('spark-query')), {
    allowInInput: true,
    when: otherEscapeGuard,
  });
  useShortcut('Ctrl+[', batch(actions.handleEscape, focus('spark-query')), {
    allowInInput: true,
    when: otherEscapeGuard,
  });
  useShortcut('Ctrl+N', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+J', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+K', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+P', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+U', actions.setQuery(''), {
    allowInInput: true,
    when: insertVimActive,
  });
  useShortcut('Cmd+Backspace', actions.setQuery(''), {
    allowInInput: true,
    when: insertVimActive,
  });
  useShortcut('Cmd+Y', actions.quickLookSelected, {
    allowInInput: true,
    when: mainLauncherActive,
  });

  useVimNormalShortcuts(normalModeActive, cheatToggle);
}
