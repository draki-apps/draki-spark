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
import { useVimNormalShortcuts } from './vim-shortcuts';

export function useLauncherShortcuts(mainLauncherActive: BoolExpr) {
  const markModeIdle = model.mark_mode.isEmpty();
  const markModeActive = markModeIdle.not();
  useShortcut('Backspace', actions.leaveTrigger(false), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive
      .and(markModeIdle)
      .and(model.query_input.isEmpty())
      .and(model.trigger_kind.eq('none').not()),
  });
  useShortcut('ArrowDown', actions.moveBy(1), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('ArrowUp', actions.moveBy(-1), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('ArrowRight', actions.previewSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(markModeIdle).and(model.can_preview_right),
  });
  useShortcut('ArrowRight', actions.drillIntoSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(markModeIdle).and(model.can_drill_right),
  });
  useShortcut('CmdOrCtrl+ArrowRight', actions.previewSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(markModeIdle).and(model.can_preview_right),
  });
  useShortcut('CmdOrCtrl+ArrowRight', actions.drillIntoSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(markModeIdle).and(model.can_drill_right),
  });
  useShortcut('ArrowLeft', actions.stepBack, {
    allowInInput: true,
    when: mainLauncherActive.and(markModeIdle).and(model.can_step_left),
  });
  useShortcut('Enter', actions.runCommand('submit-snippet'), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Enter', actions.activateSelected(false), {
    allowInInput: true,
    when: mainLauncherActive
      .and(markModeIdle)
      .and(model.show_action_drawer.not()),
  });
  useShortcut('CmdOrCtrl+Enter', actions.activateSelected(false), {
    allowInInput: true,
    when: mainLauncherActive
      .and(markModeIdle)
      .and(model.show_action_drawer.not()),
  });
  useShortcut('Tab', focusNext(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Shift+Tab', focusPrevious(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  const drawerClosed = model.show_action_drawer.not().and(markModeIdle);
  useShortcut('Tab', actions.cycleMode(1), {
    allowInInput: true,
    when: mainLauncherActive.and(drawerClosed),
  });
  useShortcut('Shift+Tab', actions.cycleMode(-1), {
    allowInInput: true,
    when: mainLauncherActive.and(drawerClosed),
  });
  useShortcut('Alt+1', actions.activateSecondary(0), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(drawerClosed),
  });
  useShortcut('Alt+2', actions.activateSecondary(1), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(drawerClosed),
  });
  useShortcut('Alt+3', actions.activateSecondary(2), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(drawerClosed),
  });
  useShortcut('Alt+4', actions.activateSecondary(3), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(drawerClosed),
  });
  useShortcut('Alt+5', actions.activateSecondary(4), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(drawerClosed),
  });
  useShortcuts(
    {
      'Shift+Enter': actions.runCommand('reveal'),
      'CmdOrCtrl+ArrowLeft': actions.stepBack,
      'CmdOrCtrl+R': actions.runCommand('reveal'),
      'CmdOrCtrl+Shift+C': actions.runCommand('copy-path'),
      'Alt+Cmd+V': actions.openClipboard,
      'Ctrl+Shift+V': actions.openClipboard,
      'CmdOrCtrl+,': actions.runCommand('settings'),
    },
    { allowInInput: true },
  );
  useShortcut('CmdOrCtrl+Shift+B', actions.runCommand('buffer'), {
    allowInInput: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('Alt+B', actions.runCommand('buffer'), {
    allowInInput: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });

  const insertVimActive = model.vim_mode
    .and(model.vim_normal.not())
    .and(markModeIdle)
    .and(mainLauncherActive);
  useShortcut('CmdOrCtrl+P', actions.previewSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(markModeIdle).and(insertVimActive.not()),
  });
  const normalModeActive = model.vim_mode
    .and(model.vim_normal)
    .and(mainLauncherActive)
    .and(model.show_cheatsheet.not());
  const cheatToggle = mainLauncherActive
    .and(markModeIdle)
    .and(model.vim_mode)
    .and(model.vim_normal.or(model.show_cheatsheet));
  const drawerOpen = model.show_action_drawer;
  const drawerNormal = drawerOpen
    .and(model.vim_mode)
    .and(model.action_drawer_normal);
  const drawerInsertVim = drawerOpen
    .and(model.vim_mode)
    .and(model.action_drawer_normal.not());
  const enterNormalGuard = model.vim_mode
    .and(model.vim_normal.not())
    .and(mainLauncherActive)
    .and(drawerOpen.not())
    .and(markModeIdle);
  const blurOnEscape = enterNormalGuard
    .or(drawerInsertVim)
    .or(drawerNormal.and(model.vim_normal))
    .or(markModeActive.and(model.vim_normal));
  const focusOnEscape = blurOnEscape.not();

  useShortcut('Escape', batch(actions.handleEscape, blur()), {
    allowInInput: true,
    when: blurOnEscape,
  });
  useShortcut('Ctrl+[', batch(actions.handleEscape, blur()), {
    allowInInput: true,
    when: blurOnEscape,
  });
  useShortcut('Escape', batch(actions.handleEscape, focus('spark-query')), {
    allowInInput: true,
    when: focusOnEscape,
  });
  useShortcut('Ctrl+[', batch(actions.handleEscape, focus('spark-query')), {
    allowInInput: true,
    when: focusOnEscape,
  });
  useShortcut('Ctrl+N', actions.moveBy(1), {
    allowInInput: true,
    repeat: true,
    when: insertVimActive.and(drawerOpen.not()),
  });
  useShortcut('Ctrl+J', actions.moveBy(1), {
    allowInInput: true,
    repeat: true,
    when: insertVimActive.and(drawerOpen.not()),
  });
  useShortcut('Ctrl+K', actions.moveBy(-1), {
    allowInInput: true,
    repeat: true,
    when: insertVimActive.and(drawerOpen.not()),
  });
  useShortcut('Ctrl+P', actions.moveBy(-1), {
    allowInInput: true,
    repeat: true,
    when: insertVimActive.and(drawerOpen.not()),
  });
  useShortcut('Ctrl+U', actions.setQuery(''), {
    allowInInput: true,
    when: insertVimActive.and(drawerOpen.not()),
  });
  useShortcut('Cmd+Backspace', actions.setQuery(''), {
    allowInInput: true,
    when: insertVimActive.and(drawerOpen.not()),
  });
  useShortcut('Cmd+Y', actions.runCommand('quick-look'), {
    allowInInput: true,
    when: mainLauncherActive.and(drawerOpen.not()),
  });

  useDrawerShortcuts(mainLauncherActive, insertVimActive);

  const toggles = mainLauncherActive
    .and(model.query_toggles.isEmpty().not())
    .and(drawerOpen.not());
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
