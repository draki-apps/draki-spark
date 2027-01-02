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
import { useDrawerShortcuts } from './drawer-shortcuts';
import { useHistoryShortcuts } from './history-shortcuts';
import { IS_MAC } from './rows';
import { useVimNormalShortcuts } from './vim-shortcuts';

export function useLauncherShortcuts(mainLauncherActive: BoolExpr) {
  const markModeIdle = model.mark_mode.isEmpty();
  const markModeActive = markModeIdle.not();
  const drawerOpen = model.show_action_drawer;
  const historyOpen = model.show_history_overlay;
  const drawerClosed = drawerOpen
    .not()
    .and(historyOpen.not())
    .and(markModeIdle);
  const activeLauncher = mainLauncherActive.and(drawerClosed);
  const emptyQueryOrVimNormal = model.query_input
    .isEmpty()
    .or(model.vim_mode.and(model.vim_normal));

  useShortcut('Backspace', actions.leaveTrigger(false), {
    allowInInput: true,
    repeat: true,
    when: activeLauncher
      .and(model.query_input.isEmpty())
      .and(model.trigger_kind.eq('none').not()),
  });
  useShortcut('ArrowDown', actions.moveBy(1), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(drawerOpen.not()).and(historyOpen.not()),
  });
  useShortcut('ArrowUp', actions.moveBy(-1), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(drawerOpen.not()).and(historyOpen.not()),
  });
  useShortcut('ArrowRight', actions.previewSelected, {
    allowInInput: true,
    when: activeLauncher
      .and(emptyQueryOrVimNormal)
      .and(model.can_preview_right),
  });
  useShortcut('ArrowRight', actions.drillIntoSelected, {
    allowInInput: true,
    when: activeLauncher.and(emptyQueryOrVimNormal).and(model.can_drill_right),
  });
  useShortcut('CmdOrCtrl+ArrowRight', actions.previewSelected, {
    allowInInput: true,
    when: activeLauncher.and(model.can_preview_right),
  });
  useShortcut('CmdOrCtrl+ArrowRight', actions.drillIntoSelected, {
    allowInInput: true,
    when: activeLauncher.and(model.can_drill_right),
  });
  useShortcut('ArrowLeft', actions.stepBack, {
    allowInInput: true,
    when: activeLauncher.and(emptyQueryOrVimNormal).and(model.can_step_left),
  });
  useShortcut('CmdOrCtrl+ArrowLeft', actions.stepBack, {
    allowInInput: true,
    when: activeLauncher.and(
      model.preview_open.or(model.trigger_kind.eq('none').not()),
    ),
  });
  useShortcut('Enter', actions.runCommand('submit-snippet'), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Enter', actions.activateSelected(false), {
    allowInInput: true,
    when: activeLauncher,
  });
  useShortcut('CmdOrCtrl+Enter', actions.activateSelected(false), {
    allowInInput: true,
    when: activeLauncher,
  });
  useShortcut('Tab', focusNext(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Shift+Tab', focusPrevious(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Tab', actions.cycleMode(1), {
    allowInInput: true,
    when: activeLauncher.and(model.mode_pills.isEmpty().not()),
  });
  useShortcut('Tab', actions.expandPreviewOrDrill, {
    allowInInput: true,
    when: activeLauncher
      .and(model.mode_pills.isEmpty())
      .and(model.can_preview_right.or(model.can_drill_right)),
  });
  useShortcut('Shift+Tab', actions.cycleMode(-1), {
    allowInInput: true,
    when: activeLauncher,
  });
  useShortcut('Alt+1', actions.activateSecondary(0), {
    allowInInput: true,
    repeat: true,
    when: activeLauncher,
  });
  useShortcut('Alt+2', actions.activateSecondary(1), {
    allowInInput: true,
    repeat: true,
    when: activeLauncher,
  });
  useShortcut('Alt+3', actions.activateSecondary(2), {
    allowInInput: true,
    repeat: true,
    when: activeLauncher,
  });
  useShortcut('Alt+4', actions.activateSecondary(3), {
    allowInInput: true,
    repeat: true,
    when: activeLauncher,
  });
  useShortcut('Alt+5', actions.activateSecondary(4), {
    allowInInput: true,
    repeat: true,
    when: activeLauncher,
  });
  useShortcuts(
    {
      'Shift+Enter': actions.runCommand('reveal'),
      'CmdOrCtrl+Shift+R': actions.runCommand('reveal'),
      'CmdOrCtrl+Shift+C': actions.runCommand('copy-path'),
      'Alt+Cmd+V': actions.historyAction('open-clipboard'),
      'Ctrl+Shift+V': actions.historyAction('open-clipboard'),
      'CmdOrCtrl+,': actions.runCommand('settings'),
    },
    { allowInInput: true, when: activeLauncher },
  );
  useShortcut('Cmd+R', actions.runCommand('reveal'), {
    allowInInput: true,
    when: IS_MAC ? activeLauncher : false,
  });
  useShortcut('CmdOrCtrl+Shift+B', actions.runCommand('buffer'), {
    allowInInput: true,
    when: activeLauncher,
  });
  useShortcut('Alt+B', actions.runCommand('buffer'), {
    allowInInput: true,
    when: activeLauncher,
  });

  const insertVimActive = model.vim_mode
    .and(model.vim_normal.not())
    .and(activeLauncher);
  const normalModeActive = model.vim_mode
    .and(model.vim_normal)
    .and(mainLauncherActive)
    .and(model.show_cheatsheet.not());
  const cheatToggle = activeLauncher
    .and(model.vim_mode)
    .and(model.vim_normal.or(model.show_cheatsheet));
  const drawerNormal = drawerOpen
    .and(model.vim_mode)
    .and(model.action_drawer_normal);
  const drawerInsertVim = drawerOpen
    .and(model.vim_mode)
    .and(model.action_drawer_normal.not());
  const enterNormalGuard = model.vim_mode
    .and(model.vim_normal.not())
    .and(activeLauncher);
  const historyNormalRestore = historyOpen
    .and(model.vim_mode)
    .and(model.vim_normal);
  const blurOnEscape = enterNormalGuard
    .or(drawerInsertVim)
    .or(drawerNormal.and(model.vim_normal))
    .or(markModeActive.and(model.vim_normal))
    .or(historyNormalRestore);
  const focusOnEscape = blurOnEscape.not();

  useShortcut('Escape', batch(actions.handleEscape, blur()), {
    allowInInput: true,
    repeat: true,
    when: blurOnEscape,
  });
  useShortcut('Ctrl+[', batch(actions.handleEscape, blur()), {
    allowInInput: true,
    repeat: true,
    when: blurOnEscape,
  });
  useShortcut('Escape', batch(actions.handleEscape, focus('spark-query')), {
    allowInInput: true,
    repeat: true,
    when: focusOnEscape,
  });
  useShortcut('Ctrl+[', batch(actions.handleEscape, focus('spark-query')), {
    allowInInput: true,
    repeat: true,
    when: focusOnEscape,
  });
  useShortcut('Ctrl+N', actions.moveBy(1), {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+J', actions.moveBy(1), {
    allowInInput: true,
    repeat: true,
    when: insertVimActive,
  });
  useShortcut('Ctrl+K', actions.moveBy(-1), {
    allowInInput: true,
    repeat: true,
    when: IS_MAC ? insertVimActive : false,
  });
  useShortcut('Ctrl+P', actions.moveBy(-1), {
    allowInInput: true,
    repeat: true,
    when: IS_MAC ? insertVimActive : false,
  });
  useShortcut('Ctrl+U', actions.setQuery(''), {
    allowInInput: true,
    when: insertVimActive,
  });
  useShortcut('Cmd+Backspace', actions.setQuery(''), {
    allowInInput: true,
    when: IS_MAC ? insertVimActive : false,
  });

  // Registered after Emacs Ctrl+P so CmdOrCtrl+P ALWAYS toggles Preview on every OS.
  useShortcut('CmdOrCtrl+P', actions.previewSelected, {
    allowInInput: true,
    when: activeLauncher.and(model.preview_open.not()),
  });
  useShortcut('CmdOrCtrl+P', actions.runCommand('close-preview'), {
    allowInInput: true,
    when: activeLauncher.and(model.preview_open),
  });
  useShortcut('Cmd+Y', actions.runCommand('quick-look'), {
    allowInInput: true,
    when: IS_MAC ? activeLauncher : false,
  });

  useDrawerShortcuts(mainLauncherActive);
  useHistoryShortcuts(mainLauncherActive, activeLauncher);

  const toggles = activeLauncher.and(model.query_toggles.isEmpty().not());
  useShortcut('Alt+Q', actions.toggleQueryFlag(0), {
    allowInInput: true,
    when: toggles,
  });
  useShortcut('Alt+W', actions.toggleQueryFlag(1), {
    allowInInput: true,
    when: toggles,
  });
  useShortcut('Alt+E', actions.toggleQueryFlag(2), {
    allowInInput: true,
    when: toggles,
  });
  useShortcut('Alt+R', actions.toggleQueryFlag(3), {
    allowInInput: true,
    when: toggles,
  });

  useVimNormalShortcuts(mainLauncherActive, normalModeActive, cheatToggle);
}
