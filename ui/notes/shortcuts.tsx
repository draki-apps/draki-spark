import { batch, focus, useShortcut } from '@draki/core';
import { actions, model } from '../../app/notes/.draki/page.gen';

export function useNotesShortcuts() {
  const notConfirming = model.confirming_delete.not();

  useShortcut('Escape', actions.handleEscape, { allowInInput: true });
  useShortcut('CmdOrCtrl+W', actions.closeNotes, { allowInInput: true });
  useShortcut('CmdOrCtrl+S', actions.saveNow, {
    allowInInput: true,
    when: notConfirming,
  });

  useShortcut(
    'CmdOrCtrl+N',
    batch(actions.createNote, focus('spark-notes-title')),
    { allowInInput: true, when: notConfirming },
  );
  useShortcut('CmdOrCtrl+D', actions.openDailyNote, {
    allowInInput: true,
    when: notConfirming,
  });
  useShortcut('CmdOrCtrl+E', actions.cycleViewMode, {
    allowInInput: true,
    when: notConfirming,
  });
  useShortcut('CmdOrCtrl+\\', actions.toggleSidebar, {
    allowInInput: true,
    when: notConfirming,
  });
  useShortcut('CmdOrCtrl+Shift+P', actions.togglePinActive, {
    allowInInput: true,
    when: notConfirming,
  });

  // Zero-friction note switching: CmdOrCtrl+J/K works everywhere (including inside inputs),
  // while ArrowUp/ArrowDown navigates notes whenever focus is outside text inputs/editor.
  useShortcut('CmdOrCtrl+J', actions.selectNextNote, {
    allowInInput: true,
    when: notConfirming,
  });
  useShortcut('CmdOrCtrl+K', actions.selectPrevNote, {
    allowInInput: true,
    when: notConfirming,
  });
  useShortcut('ArrowDown', actions.selectNextNote, {
    allowInInput: false,
    when: notConfirming,
  });
  useShortcut('ArrowUp', actions.selectPrevNote, {
    allowInInput: false,
    when: notConfirming,
  });

  // CmdOrCtrl+F focuses the instant filter input, expanding the sidebar first if collapsed.
  useShortcut('CmdOrCtrl+F', focus('spark-notes-search'), {
    allowInInput: true,
    when: notConfirming.and(model.sidebar_collapsed.not()),
  });
  useShortcut(
    'CmdOrCtrl+F',
    batch(actions.toggleSidebar, focus('spark-notes-search')),
    {
      allowInInput: true,
      when: notConfirming.and(model.sidebar_collapsed),
    },
  );
}
