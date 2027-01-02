import {
  batch,
  blur,
  Column,
  Container,
  focus,
  snapToEnd,
  useShortcut,
  useTheme,
} from '@draki/core';
import { GpuiGlass } from '@draki/gpui-core';
import { ContextBar } from '../components/context-bar';
import { HistoryDrawer } from '../components/history-drawer';
import { LauncherView } from '../components/launcher-view';
import { NotesDrawer } from '../components/notes-drawer';
import { SettingsPanel } from '../components/settings-panel';
import { actions, model } from './.draki/page.gen';

export default function SparkPreviewPage() {
  const theme = useTheme();
  const inHistory = model.show_history_search;
  const inNotes = model.show_notes_drawer;
  const inLauncher = model.show_settings
    .not()
    .and(inNotes.not())
    .and(inHistory.not());

  useShortcut('CmdOrCtrl+,', actions.toggleSettings, { allowInInput: true });
  useShortcut(
    'CmdOrCtrl+Shift+N',
    batch(actions.toggleNotesDrawer, focus('notes-quick-input')),
    { allowInInput: true },
  );

  // Ctrl+R Fuzzy Searchable History shortcuts
  useShortcut(
    'Escape',
    batch(
      actions.closeHistoryRestore,
      focus('preview-query'),
      snapToEnd('preview-query'),
    ),
    { allowInInput: true, when: inHistory },
  );
  useShortcut('ArrowDown', actions.historyMoveDown, {
    allowInInput: true,
    repeat: true,
    when: inHistory,
  });
  useShortcut('Ctrl+R', actions.historyMoveDown, {
    allowInInput: true,
    repeat: true,
    when: inHistory,
  });
  useShortcut('Ctrl+N', actions.historyMoveDown, {
    allowInInput: true,
    repeat: true,
    when: inHistory,
  });
  useShortcut('ArrowUp', actions.historyMoveUp, {
    allowInInput: true,
    repeat: true,
    when: inHistory,
  });
  useShortcut('Ctrl+P', actions.historyMoveUp, {
    allowInInput: true,
    repeat: true,
    when: inHistory,
  });
  useShortcut(
    'Enter',
    batch(
      actions.historyConfirm,
      focus('preview-query'),
      snapToEnd('preview-query'),
    ),
    { allowInInput: true, when: inHistory },
  );

  // Quick Notes Scratchpad Drawer shortcuts
  useShortcut(
    'Escape',
    batch(actions.closeNotesDrawer, focus('preview-query')),
    {
      allowInInput: true,
      when: inNotes,
    },
  );
  useShortcut('CmdOrCtrl+S', actions.syncWebdavNow, {
    allowInInput: true,
    when: inNotes,
  });

  // Launcher Zsh-style ghost autosuggestion & history navigation shortcuts
  useShortcut(
    'Ctrl+E',
    batch(
      actions.acceptGhost,
      focus('preview-query'),
      snapToEnd('preview-query'),
    ),
    { allowInInput: true, when: inLauncher.and(model.has_ghost) },
  );
  useShortcut(
    'Alt+ArrowRight',
    batch(
      actions.acceptGhostWord,
      focus('preview-query'),
      snapToEnd('preview-query'),
    ),
    { allowInInput: true, when: inLauncher.and(model.has_ghost) },
  );
  useShortcut(
    'Alt+ArrowUp',
    batch(
      actions.historyPrev,
      focus('preview-query'),
      snapToEnd('preview-query'),
    ),
    { allowInInput: true, repeat: true, when: inLauncher },
  );
  useShortcut(
    'Alt+ArrowDown',
    batch(
      actions.historyNext,
      focus('preview-query'),
      snapToEnd('preview-query'),
    ),
    { allowInInput: true, repeat: true, when: inLauncher },
  );
  useShortcut(
    'Ctrl+R',
    batch(actions.openHistorySearch, focus('preview-history-query')),
    { allowInInput: true, when: inLauncher },
  );

  useShortcut('Tab', actions.cycleModeNext, {
    allowInInput: true,
    when: inLauncher.and(model.has_mode_pills),
  });
  useShortcut('Shift+Tab', actions.cycleModePrev, {
    allowInInput: true,
    when: inLauncher.and(model.has_mode_pills),
  });

  useShortcut('ArrowDown', actions.moveDown, {
    allowInInput: true,
    repeat: true,
    when: inLauncher,
  });
  useShortcut('ArrowUp', actions.moveUp, {
    allowInInput: true,
    repeat: true,
    when: inLauncher,
  });
  useShortcut('Enter', batch(actions.confirmSelected, theme.set('light')), {
    allowInInput: true,
    when: inLauncher.and(model.selected_is_dark_control).and(model.dark_mode),
  });
  useShortcut('Enter', batch(actions.confirmSelected, theme.set('dark')), {
    allowInInput: true,
    when: inLauncher
      .and(model.selected_is_dark_control)
      .and(model.dark_mode.not()),
  });
  useShortcut('Enter', actions.confirmSelected, {
    allowInInput: true,
    when: inLauncher.and(model.selected_is_dark_control.not()),
  });
  useShortcut('Alt+1', actions.runFooterSlot('0'), {
    allowInInput: true,
    when: inLauncher,
  });
  useShortcut('Alt+2', actions.runFooterSlot('1'), {
    allowInInput: true,
    when: inLauncher,
  });
  useShortcut('Alt+3', actions.runFooterSlot('2'), {
    allowInInput: true,
    when: inLauncher,
  });
  useShortcut('Alt+4', actions.runFooterSlot('3'), {
    allowInInput: true,
    when: inLauncher,
  });
  useShortcut('Alt+5', actions.runFooterSlot('4'), {
    allowInInput: true,
    when: inLauncher,
  });

  useShortcut('Escape', batch(actions.enterNormal, blur()), {
    allowInInput: true,
    when: model.vim_mode.and(model.vim_normal.not()).and(inLauncher),
  });
  useShortcut('Escape', batch(actions.enterNormal, focus('preview-query')), {
    allowInInput: true,
    when: model.vim_normal.or(model.show_settings),
  });

  const inVimNormal = inLauncher.and(model.vim_normal);
  useShortcut('i', batch(actions.enterInsert, focus('preview-query')), {
    when: inVimNormal,
  });
  useShortcut('/', batch(actions.enterInsert, focus('preview-query')), {
    when: inVimNormal,
  });
  useShortcut('j', actions.moveDown, { when: inVimNormal });
  useShortcut('k', actions.moveUp, { when: inVimNormal });
  useShortcut('Space', batch(actions.vimSpace, theme.set('light')), {
    when: inVimNormal.and(model.selected_is_dark_control).and(model.dark_mode),
  });
  useShortcut('Space', batch(actions.vimSpace, theme.set('dark')), {
    when: inVimNormal
      .and(model.selected_is_dark_control)
      .and(model.dark_mode.not()),
  });
  useShortcut('Space', actions.vimSpace, {
    when: inVimNormal.and(model.selected_is_dark_control.not()),
  });
  useShortcut('1', actions.leapRow('1'), { when: inVimNormal });
  useShortcut('2', actions.leapRow('2'), { when: inVimNormal });
  useShortcut('3', actions.leapRow('3'), { when: inVimNormal });
  useShortcut('4', actions.leapRow('4'), { when: inVimNormal });
  useShortcut('5', actions.leapRow('5'), { when: inVimNormal });
  useShortcut('6', actions.leapRow('6'), { when: inVimNormal });
  useShortcut('7', actions.leapRow('7'), { when: inVimNormal });
  useShortcut('8', actions.leapRow('8'), { when: inVimNormal });
  useShortcut('9', actions.leapRow('9'), { when: inVimNormal });
  useShortcut('a', actions.vimFooterLetter('0'), { when: inVimNormal });
  useShortcut('s', actions.vimFooterLetter('1'), { when: inVimNormal });
  useShortcut('d', actions.vimFooterLetter('2'), { when: inVimNormal });
  useShortcut('f', actions.vimFooterLetter('3'), { when: inVimNormal });
  useShortcut('g', actions.vimFooterLetter('4'), { when: inVimNormal });

  return (
    <Container class="w-full h-full bg-[#e9edf5] dark:bg-[#090b10] p-4">
      <Column class="w-full h-full items-center gap-3">
        <ContextBar />
        <GpuiGlass class="w-[820px] h-[516px] rounded-[22px] bg-[#f7f8fa]/88 dark:bg-[#0e1118]/92 border border-white/70 dark:border-white/14 shadow-2xl overflow-hidden">
          {model.show_settings.branch(
            <SettingsPanel />,
            model.show_notes_drawer.branch(
              <NotesDrawer />,
              model.show_history_search.branch(
                <HistoryDrawer />,
                <LauncherView />,
              ),
            ),
          )}
        </GpuiGlass>
      </Column>
    </Container>
  );
}
