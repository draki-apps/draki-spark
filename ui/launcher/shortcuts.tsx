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
  useShortcut('Backspace', actions.leaveTrigger(false), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive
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
  useShortcut('Enter', actions.activateSelected(false), {
    allowInInput: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('CmdOrCtrl+Enter', actions.activateSelected(false), {
    allowInInput: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('Tab', focusNext(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  useShortcut('Shift+Tab', focusPrevious(), {
    allowInInput: true,
    when: model.show_snippet_fill,
  });
  const drawerClosed = model.show_action_drawer.not();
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
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('Alt+2', actions.activateSecondary(1), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('Alt+3', actions.activateSecondary(2), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('Alt+4', actions.activateSecondary(3), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('Alt+5', actions.activateSecondary(4), {
    allowInInput: true,
    repeat: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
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
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });
  useShortcut('Alt+B', actions.toggleBufferSelected, {
    allowInInput: true,
    when: mainLauncherActive.and(model.show_action_drawer.not()),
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
    when: insertVimActive,
  });
  useShortcut('Ctrl+P', actions.moveBy(-1), {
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
    when: mainLauncherActive.and(model.show_action_drawer.not()),
  });

  const drawerOpen = model.show_action_drawer;
  useShortcut(
    'Cmd+K',
    batch(actions.setActionDrawer(true), focus('spark-drawer-query')),
    {
      allowInInput: true,
      when: mainLauncherActive.and(drawerOpen.not()),
    },
  );
  useShortcut(
    'Cmd+K',
    batch(actions.setActionDrawer(false), focus('spark-query')),
    {
      allowInInput: true,
      when: drawerOpen,
    },
  );
  useShortcut(
    'Ctrl+K',
    batch(actions.setActionDrawer(true), focus('spark-drawer-query')),
    {
      allowInInput: true,
      when: mainLauncherActive.and(drawerOpen.not()).and(insertVimActive.not()),
    },
  );
  useShortcut(
    'Ctrl+K',
    batch(actions.setActionDrawer(false), focus('spark-query')),
    {
      allowInInput: true,
      when: drawerOpen.and(insertVimActive.not()),
    },
  );
  useShortcut('ArrowDown', actions.moveDrawer(1), {
    allowInInput: true,
    repeat: true,
    when: drawerOpen,
  });
  useShortcut('ArrowUp', actions.moveDrawer(-1), {
    allowInInput: true,
    repeat: true,
    when: drawerOpen,
  });
  useShortcut('Enter', actions.activateDrawer, {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('1', actions.activateDrawerIndex(0), {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('2', actions.activateDrawerIndex(1), {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('3', actions.activateDrawerIndex(2), {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('4', actions.activateDrawerIndex(3), {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('5', actions.activateDrawerIndex(4), {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('6', actions.activateDrawerIndex(5), {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('7', actions.activateDrawerIndex(6), {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('8', actions.activateDrawerIndex(7), {
    allowInInput: true,
    when: drawerOpen,
  });
  useShortcut('9', actions.activateDrawerIndex(8), {
    allowInInput: true,
    when: drawerOpen,
  });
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

  useVimNormalShortcuts(normalModeActive, cheatToggle);
}
