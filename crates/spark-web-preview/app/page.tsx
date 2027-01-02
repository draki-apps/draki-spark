import {
  batch,
  blur,
  Column,
  Container,
  focus,
  useShortcut,
  useTheme,
} from '@draki/core';
import { GpuiGlass } from '@draki/gpui-core';
import { ContextBar } from '../components/context-bar';
import { LauncherView } from '../components/launcher-view';
import { SettingsPanel } from '../components/settings-panel';
import { actions, model } from './.draki/page.gen';

export default function SparkPreviewPage() {
  const theme = useTheme();
  const inLauncher = model.show_settings.not();

  useShortcut('CmdOrCtrl+,', actions.toggleSettings, { allowInInput: true });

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

  useShortcut('i', batch(actions.enterInsert, focus('preview-query')), {
    when: model.vim_normal,
  });
  useShortcut('/', batch(actions.enterInsert, focus('preview-query')), {
    when: model.vim_normal,
  });
  useShortcut('j', actions.moveDown, { when: model.vim_normal });
  useShortcut('k', actions.moveUp, { when: model.vim_normal });
  useShortcut('Space', batch(actions.vimSpace, theme.set('light')), {
    when: model.vim_normal
      .and(model.selected_is_dark_control)
      .and(model.dark_mode),
  });
  useShortcut('Space', batch(actions.vimSpace, theme.set('dark')), {
    when: model.vim_normal
      .and(model.selected_is_dark_control)
      .and(model.dark_mode.not()),
  });
  useShortcut('Space', actions.vimSpace, {
    when: model.vim_normal.and(model.selected_is_dark_control.not()),
  });
  useShortcut('1', actions.leapRow('1'), { when: model.vim_normal });
  useShortcut('2', actions.leapRow('2'), { when: model.vim_normal });
  useShortcut('3', actions.leapRow('3'), { when: model.vim_normal });
  useShortcut('4', actions.leapRow('4'), { when: model.vim_normal });
  useShortcut('5', actions.leapRow('5'), { when: model.vim_normal });
  useShortcut('6', actions.leapRow('6'), { when: model.vim_normal });
  useShortcut('7', actions.leapRow('7'), { when: model.vim_normal });
  useShortcut('8', actions.leapRow('8'), { when: model.vim_normal });
  useShortcut('9', actions.leapRow('9'), { when: model.vim_normal });
  useShortcut('a', actions.vimFooterLetter('0'), { when: model.vim_normal });
  useShortcut('s', actions.vimFooterLetter('1'), { when: model.vim_normal });
  useShortcut('d', actions.vimFooterLetter('2'), { when: model.vim_normal });
  useShortcut('f', actions.vimFooterLetter('3'), { when: model.vim_normal });
  useShortcut('g', actions.vimFooterLetter('4'), { when: model.vim_normal });
  return (
    <Container class="w-full h-full bg-[#e9edf5] dark:bg-[#090b10] p-4">
      <Column class="w-full h-full items-center gap-3">
        <ContextBar />
        <GpuiGlass class="w-[820px] h-[516px] rounded-[22px] bg-[#f7f8fa]/88 dark:bg-[#0e1118]/92 border border-white/70 dark:border-white/14 shadow-2xl overflow-hidden">
          {model.show_settings.branch(<SettingsPanel />, <LauncherView />)}
        </GpuiGlass>
      </Column>
    </Container>
  );
}
