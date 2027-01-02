import {
  type BoolExpr,
  batch,
  focus,
  snapToEnd,
  useShortcut,
} from '@draki/core';
import { actions, model } from '../../app/.draki/page.gen';
import { IS_MAC } from './rows';

export function useHistoryShortcuts(
  mainLauncherActive: BoolExpr,
  activeLauncher: BoolExpr,
) {
  const historyOpen = model.show_history_overlay;
  const canOpenHistory = mainLauncherActive
    .and(model.show_action_drawer.not())
    .and(historyOpen.not())
    .and(model.mark_mode.isEmpty());
  const insertHistoryActive = activeLauncher.and(
    model.vim_mode.and(model.vim_normal).not(),
  );
  const ghostActive = insertHistoryActive.and(
    model.ghost_suffix.isEmpty().not(),
  );

  // Ctrl+R across ALL 3 OSes (Default, Vim Insert, and Vim Normal modes).
  useShortcut(
    'Ctrl+R',
    batch(actions.historyAction('open'), focus('spark-history-query')),
    {
      allowInInput: true,
      when: canOpenHistory,
    },
  );
  // Pressing Ctrl+R again inside the History overlay steps to the next older match.
  useShortcut('Ctrl+R', actions.historyAction('open'), {
    allowInInput: true,
    repeat: true,
    when: historyOpen,
  });
  useShortcut('Ctrl+Shift+R', actions.historyAction('overlay-prev'), {
    allowInInput: true,
    repeat: true,
    when: historyOpen,
  });

  // Overlay navigation & actions.
  useShortcut('ArrowDown', actions.historyAction('overlay-next'), {
    allowInInput: true,
    repeat: true,
    when: historyOpen,
  });
  useShortcut('ArrowUp', actions.historyAction('overlay-prev'), {
    allowInInput: true,
    repeat: true,
    when: historyOpen,
  });
  useShortcut('Ctrl+N', actions.historyAction('overlay-next'), {
    allowInInput: true,
    repeat: true,
    when: historyOpen,
  });
  useShortcut('Ctrl+J', actions.historyAction('overlay-next'), {
    allowInInput: true,
    repeat: true,
    when: historyOpen,
  });
  useShortcut('Ctrl+P', actions.historyAction('overlay-prev'), {
    allowInInput: true,
    repeat: true,
    when: IS_MAC ? historyOpen : false,
  });
  useShortcut('Ctrl+K', actions.historyAction('overlay-prev'), {
    allowInInput: true,
    repeat: true,
    when: IS_MAC ? historyOpen : false,
  });
  useShortcut('Ctrl+U', actions.setHistoryQuery(''), {
    allowInInput: true,
    when: historyOpen,
  });
  useShortcut(
    'Enter',
    batch(
      actions.historyAction('overlay-enter'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    {
      allowInInput: true,
      when: historyOpen,
    },
  );
  useShortcut(
    'Tab',
    batch(
      actions.historyAction('overlay-tab'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    {
      allowInInput: true,
      when: historyOpen,
    },
  );
  useShortcut('Backspace', actions.historyAction('overlay-delete'), {
    allowInInput: true,
    repeat: true,
    when: historyOpen.and(model.history_query.isEmpty()),
  });
  useShortcut('Shift+Backspace', actions.historyAction('overlay-delete'), {
    allowInInput: true,
    when: historyOpen,
  });
  useShortcut('Shift+Delete', actions.historyAction('overlay-delete'), {
    allowInInput: true,
    when: historyOpen,
  });

  // Zsh-style draft-preserving history cycling in Default / Vim Insert mode.
  useShortcut(
    'Alt+ArrowUp',
    batch(
      actions.historyAction('prev'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    {
      allowInInput: true,
      repeat: true,
      when: insertHistoryActive,
    },
  );
  useShortcut(
    'Alt+ArrowDown',
    batch(
      actions.historyAction('next'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    {
      allowInInput: true,
      repeat: true,
      when: insertHistoryActive,
    },
  );

  // Full inline ghost autosuggestion accept (Ctrl+E across ALL 3 OSes).
  useShortcut(
    'Ctrl+E',
    batch(
      actions.historyAction('accept-full'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    {
      allowInInput: true,
      when: ghostActive,
    },
  );

  // Word-by-word inline ghost accept (Alt+ArrowRight / Alt+F when ghost suffix active).
  useShortcut(
    'Alt+ArrowRight',
    batch(
      actions.historyAction('accept-word'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    {
      allowInInput: true,
      repeat: true,
      when: ghostActive,
    },
  );
  useShortcut(
    'Alt+F',
    batch(
      actions.historyAction('accept-word'),
      focus('spark-query'),
      snapToEnd('spark-query'),
    ),
    {
      allowInInput: true,
      repeat: true,
      when: ghostActive,
    },
  );
}
