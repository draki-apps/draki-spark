import { type BoolExpr, batch, blur, focus, useShortcut } from '@draki/core';
import { actions, model } from '../../app/.draki/page.gen';
import { IS_MAC } from './rows';

const DRAWER_SLOTS = [
  ['1', 0],
  ['2', 1],
  ['3', 2],
  ['4', 3],
  ['5', 4],
  ['6', 5],
  ['7', 6],
  ['8', 7],
  ['9', 8],
] as const;

export function useDrawerShortcuts(mainLauncherActive: BoolExpr) {
  const drawerOpen = model.show_action_drawer;
  const markModeIdle = model.mark_mode.isEmpty();
  const canOpenDrawer = mainLauncherActive
    .and(drawerOpen.not())
    .and(model.show_history_overlay.not())
    .and(markModeIdle);
  const drawerNormal = drawerOpen
    .and(model.vim_mode)
    .and(model.action_drawer_normal);
  const drawerInsertVim = drawerOpen
    .and(model.vim_mode)
    .and(model.action_drawer_normal.not());
  const launcherInNormal = model.vim_mode.and(model.vim_normal);

  useShortcut('ArrowDown', actions.drawerMode('next'), {
    allowInInput: true,
    repeat: true,
    when: drawerOpen,
  });
  useShortcut('ArrowUp', actions.drawerMode('prev'), {
    allowInInput: true,
    repeat: true,
    when: drawerOpen,
  });
  useShortcut('Ctrl+N', actions.drawerMode('next'), {
    allowInInput: true,
    repeat: true,
    when: drawerInsertVim,
  });
  useShortcut('Ctrl+J', actions.drawerMode('next'), {
    allowInInput: true,
    repeat: true,
    when: drawerInsertVim,
  });
  useShortcut('Ctrl+P', actions.drawerMode('prev'), {
    allowInInput: true,
    repeat: true,
    when: IS_MAC ? drawerInsertVim : false,
  });
  useShortcut('Ctrl+K', actions.drawerMode('prev'), {
    allowInInput: true,
    repeat: true,
    when: IS_MAC ? drawerInsertVim : false,
  });
  useShortcut('Ctrl+U', actions.setActionDrawerQuery(''), {
    allowInInput: true,
    when: drawerInsertVim,
  });

  // Registered after Emacs Ctrl+K so CmdOrCtrl+K ALWAYS toggles Action Drawer on every OS.
  useShortcut('CmdOrCtrl+K', batch(actions.drawerMode('open'), blur()), {
    allowInInput: true,
    when: canOpenDrawer.and(launcherInNormal),
  });
  useShortcut(
    'CmdOrCtrl+K',
    batch(actions.drawerMode('open'), focus('spark-drawer-query')),
    {
      allowInInput: true,
      when: canOpenDrawer.and(launcherInNormal.not()),
    },
  );
  useShortcut('CmdOrCtrl+K', batch(actions.drawerMode('close'), blur()), {
    allowInInput: true,
    when: drawerOpen.and(launcherInNormal),
  });
  useShortcut(
    'CmdOrCtrl+K',
    batch(actions.drawerMode('close'), focus('spark-query')),
    {
      allowInInput: true,
      when: drawerOpen.and(launcherInNormal.not()),
    },
  );

  useShortcut('J', actions.drawerMode('next'), {
    allowInInput: true,
    repeat: true,
    when: drawerNormal,
  });
  useShortcut('K', actions.drawerMode('prev'), {
    allowInInput: true,
    repeat: true,
    when: drawerNormal,
  });
  useShortcut('0', actions.drawerMode('first'), {
    allowInInput: true,
    when: drawerNormal,
  });
  useShortcut('Shift+G', actions.drawerMode('last'), {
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
  useShortcut('L', actions.activateDrawerIndex(model.action_drawer_index), {
    allowInInput: true,
    when: drawerNormal.and(launcherInNormal),
  });
  useShortcut(
    'L',
    batch(
      actions.activateDrawerIndex(model.action_drawer_index),
      focus('spark-query'),
    ),
    {
      allowInInput: true,
      when: drawerNormal.and(launcherInNormal.not()),
    },
  );
  useShortcut('Space', actions.activateDrawerIndex(model.action_drawer_index), {
    allowInInput: true,
    when: drawerNormal.and(launcherInNormal),
  });
  useShortcut(
    'Space',
    batch(
      actions.activateDrawerIndex(model.action_drawer_index),
      focus('spark-query'),
    ),
    {
      allowInInput: true,
      when: drawerNormal.and(launcherInNormal.not()),
    },
  );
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
  useShortcut('Enter', actions.activateDrawerIndex(model.action_drawer_index), {
    allowInInput: true,
    when: drawerOpen.and(launcherInNormal),
  });
  useShortcut(
    'Enter',
    batch(
      actions.activateDrawerIndex(model.action_drawer_index),
      focus('spark-query'),
    ),
    {
      allowInInput: true,
      when: drawerOpen.and(launcherInNormal.not()),
    },
  );

  // Bare 1..9 strictly in Vim drawer Normal mode; Alt+1..9 and CmdOrCtrl+1..9 work while filtering.
  for (const [digit, slot] of DRAWER_SLOTS) {
    useShortcut(digit, actions.activateDrawerIndex(slot), {
      allowInInput: true,
      when: drawerNormal.and(launcherInNormal),
    });
    useShortcut(
      digit,
      batch(actions.activateDrawerIndex(slot), focus('spark-query')),
      {
        allowInInput: true,
        when: drawerNormal.and(launcherInNormal.not()),
      },
    );
    useShortcut(`Alt+${digit}`, actions.activateDrawerIndex(slot), {
      allowInInput: true,
      when: drawerOpen.and(launcherInNormal),
    });
    useShortcut(
      `Alt+${digit}`,
      batch(actions.activateDrawerIndex(slot), focus('spark-query')),
      {
        allowInInput: true,
        when: drawerOpen.and(launcherInNormal.not()),
      },
    );
    useShortcut(`CmdOrCtrl+${digit}`, actions.activateDrawerIndex(slot), {
      allowInInput: true,
      when: drawerOpen.and(launcherInNormal),
    });
    useShortcut(
      `CmdOrCtrl+${digit}`,
      batch(actions.activateDrawerIndex(slot), focus('spark-query')),
      {
        allowInInput: true,
        when: drawerOpen.and(launcherInNormal.not()),
      },
    );
  }
}
