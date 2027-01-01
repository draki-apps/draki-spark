import { type BoolExpr, batch, blur, focus, useShortcut } from '@draki/core';
import { actions, model } from '../../app/.draki/page.gen';

export function useDrawerShortcuts(
  mainLauncherActive: BoolExpr,
  insertVimActive: BoolExpr,
) {
  const drawerOpen = model.show_action_drawer;
  const drawerNormal = drawerOpen
    .and(model.vim_mode)
    .and(model.action_drawer_normal);
  const drawerInsertVim = drawerOpen
    .and(model.vim_mode)
    .and(model.action_drawer_normal.not());
  const launcherInNormal = model.vim_mode.and(model.vim_normal);

  useShortcut('Cmd+K', batch(actions.drawerMode('open'), blur()), {
    allowInInput: true,
    when: mainLauncherActive.and(drawerOpen.not()).and(launcherInNormal),
  });
  useShortcut(
    'Cmd+K',
    batch(actions.drawerMode('open'), focus('spark-drawer-query')),
    {
      allowInInput: true,
      when: mainLauncherActive
        .and(drawerOpen.not())
        .and(launcherInNormal.not()),
    },
  );
  useShortcut('Cmd+K', batch(actions.drawerMode('close'), blur()), {
    allowInInput: true,
    when: drawerOpen.and(launcherInNormal),
  });
  useShortcut(
    'Cmd+K',
    batch(actions.drawerMode('close'), focus('spark-query')),
    {
      allowInInput: true,
      when: drawerOpen.and(launcherInNormal.not()),
    },
  );
  useShortcut(
    'Ctrl+K',
    batch(actions.drawerMode('open'), focus('spark-drawer-query')),
    {
      allowInInput: true,
      when: mainLauncherActive.and(drawerOpen.not()).and(insertVimActive.not()),
    },
  );
  useShortcut(
    'Ctrl+K',
    batch(actions.drawerMode('close'), focus('spark-query')),
    {
      allowInInput: true,
      when: drawerOpen.and(model.vim_mode.not()),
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
  useShortcut('Ctrl+N', actions.moveDrawer(1), {
    allowInInput: true,
    repeat: true,
    when: drawerInsertVim,
  });
  useShortcut('Ctrl+J', actions.moveDrawer(1), {
    allowInInput: true,
    repeat: true,
    when: drawerInsertVim,
  });
  useShortcut('Ctrl+P', actions.moveDrawer(-1), {
    allowInInput: true,
    repeat: true,
    when: drawerInsertVim,
  });
  useShortcut('Ctrl+K', actions.moveDrawer(-1), {
    allowInInput: true,
    repeat: true,
    when: drawerInsertVim,
  });
  useShortcut('Ctrl+U', actions.setActionDrawerQuery(''), {
    allowInInput: true,
    when: drawerInsertVim,
  });
  useShortcut('J', actions.moveDrawer(1), {
    allowInInput: true,
    repeat: true,
    when: drawerNormal,
  });
  useShortcut('K', actions.moveDrawer(-1), {
    allowInInput: true,
    repeat: true,
    when: drawerNormal,
  });
  useShortcut('0', actions.moveDrawer(-10000), {
    allowInInput: true,
    when: drawerNormal,
  });
  useShortcut('Shift+G', actions.moveDrawer(10000), {
    allowInInput: true,
    when: drawerNormal,
  });
  useShortcut(
    'I',
    batch(actions.drawerMode('insert'), focus('spark-drawer-query')),
    { allowInInput: true, when: drawerNormal },
  );
  useShortcut(
    '/',
    batch(actions.drawerMode('insert'), focus('spark-drawer-query')),
    { allowInInput: true, when: drawerNormal },
  );
  useShortcut('L', actions.activateDrawer, {
    allowInInput: true,
    when: drawerNormal,
  });
  useShortcut('Space', actions.activateDrawer, {
    allowInInput: true,
    when: drawerNormal,
  });
  useShortcut('H', batch(actions.drawerMode('close'), blur()), {
    allowInInput: true,
    when: drawerNormal.and(launcherInNormal),
  });
  useShortcut('H', batch(actions.drawerMode('close'), focus('spark-query')), {
    allowInInput: true,
    when: drawerNormal.and(launcherInNormal.not()),
  });
  useShortcut('Q', batch(actions.drawerMode('close'), blur()), {
    allowInInput: true,
    when: drawerNormal.and(launcherInNormal),
  });
  useShortcut('Q', batch(actions.drawerMode('close'), focus('spark-query')), {
    allowInInput: true,
    when: drawerNormal.and(launcherInNormal.not()),
  });
  useShortcut('Enter', actions.activateDrawer, {
    allowInInput: true,
    when: drawerOpen,
  });
  const drawerDigits = drawerOpen.and(
    model.vim_mode.not().or(model.action_drawer_normal),
  );
  useShortcut('1', actions.activateDrawerIndex(0), {
    allowInInput: true,
    when: drawerDigits,
  });
  useShortcut('2', actions.activateDrawerIndex(1), {
    allowInInput: true,
    when: drawerDigits,
  });
  useShortcut('3', actions.activateDrawerIndex(2), {
    allowInInput: true,
    when: drawerDigits,
  });
  useShortcut('4', actions.activateDrawerIndex(3), {
    allowInInput: true,
    when: drawerDigits,
  });
  useShortcut('5', actions.activateDrawerIndex(4), {
    allowInInput: true,
    when: drawerDigits,
  });
  useShortcut('6', actions.activateDrawerIndex(5), {
    allowInInput: true,
    when: drawerDigits,
  });
  useShortcut('7', actions.activateDrawerIndex(6), {
    allowInInput: true,
    when: drawerDigits,
  });
  useShortcut('8', actions.activateDrawerIndex(7), {
    allowInInput: true,
    when: drawerDigits,
  });
  useShortcut('9', actions.activateDrawerIndex(8), {
    allowInInput: true,
    when: drawerDigits,
  });
}
