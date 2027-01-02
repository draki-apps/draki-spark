import {
  Button,
  batch,
  Column,
  Container,
  focus,
  Row,
  Spacer,
  snapToEnd,
  Text,
  useTheme,
} from '@draki/core';
import { ClockCounterClockwiseIcon } from '@phosphor-icons/react/dist/ssr/ClockCounterClockwise';
import { GearSixIcon } from '@phosphor-icons/react/dist/ssr/GearSix';
import { MoonIcon } from '@phosphor-icons/react/dist/ssr/Moon';
import { NotePencilIcon } from '@phosphor-icons/react/dist/ssr/NotePencil';
import { SunIcon } from '@phosphor-icons/react/dist/ssr/Sun';
import { actions, model } from '../app/.draki/page.gen';
import { geist, geistMono } from '../app/fonts';

import { CTX_PILL, PRESET_CHIP } from './classes';

export function ContextBar() {
  const theme = useTheme();
  return (
    <Container class="w-[820px] px-3 py-2 rounded-2xl bg-white/75 dark:bg-[#12151f]/90 border border-black/8 dark:border-white/10">
      <Column class="w-full gap-1.5">
        <Row class="w-full items-center gap-1.5">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10px] font-semibold text-[#5a5c60] dark:text-[#8c93a6]"
          >
            CONTEXT
          </Text>
          <Button
            data-active={model.context_app.eq('finder')}
            onClick={actions.setContext('finder')}
            class={CTX_PILL}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
            >
              Finder
            </Text>
          </Button>
          <Button
            data-active={model.context_app.eq('browser')}
            onClick={actions.setContext('browser')}
            class={CTX_PILL}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
            >
              Browser
            </Text>
          </Button>
          <Button
            data-active={model.context_app.eq('terminal')}
            onClick={actions.setContext('terminal')}
            class={CTX_PILL}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
            >
              Terminal
            </Text>
          </Button>
          <Button
            data-active={model.context_app.eq('editor')}
            onClick={actions.setContext('editor')}
            class={CTX_PILL}
          >
            <Text
              style={{ fontFamily: geist }}
              class="text-[11px] font-medium text-[#151821] dark:text-[#eceef4]"
            >
              VS Code
            </Text>
          </Button>

          <Spacer />

          <Button
            data-active={model.show_notes_drawer}
            onClick={batch(
              actions.toggleNotesDrawer,
              focus('notes-quick-input'),
            )}
            class={PRESET_CHIP}
          >
            <Row class="items-center gap-1.5">
              <NotePencilIcon className="size-3.5 text-[#f59e0b]" />
              <Text
                style={{ fontFamily: geist }}
                class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
              >
                {model.show_notes_drawer.select('Launcher', 'Quick Notes')}
              </Text>
            </Row>
          </Button>

          <Button
            data-active={model.show_history_search}
            onClick={batch(
              actions.openHistorySearch,
              focus('preview-history-query'),
            )}
            class={PRESET_CHIP}
          >
            <Row class="items-center gap-1.5">
              <ClockCounterClockwiseIcon className="size-3.5 text-[#2b8cff]" />
              <Text
                style={{ fontFamily: geist }}
                class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
              >
                History ⌃R
              </Text>
            </Row>
          </Button>

          {model.dark_mode.branch(
            <Button
              onClick={batch(actions.toggleTheme, theme.set('light'))}
              class={PRESET_CHIP}
            >
              <Row class="items-center gap-1.5">
                <SunIcon className="size-3.5 text-[#f59e0b]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                >
                  Light
                </Text>
              </Row>
            </Button>,
            <Button
              onClick={batch(actions.toggleTheme, theme.set('dark'))}
              class={PRESET_CHIP}
            >
              <Row class="items-center gap-1.5">
                <MoonIcon className="size-3.5 text-[#6366f1]" />
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
                >
                  Dark
                </Text>
              </Row>
            </Button>,
          )}

          <Button onClick={actions.toggleSettings} class={PRESET_CHIP}>
            <Row class="items-center gap-1.5">
              <GearSixIcon className="size-3.5 text-[#2b8cff]" />
              <Text
                style={{ fontFamily: geist }}
                class="text-[11px] font-medium text-[#1d2025] dark:text-[#e6e8ee]"
              >
                {model.show_settings.select('Back', 'Settings')}
              </Text>
            </Row>
          </Button>
        </Row>

        <Row class="w-full items-center gap-1.5">
          <Text
            style={{ fontFamily: geistMono }}
            class="text-[10px] font-semibold text-[#5a5c60] dark:text-[#8c93a6]"
          >
            TRY
          </Text>
          <Button onClick={actions.runPreset('note #work')} class={PRESET_CHIP}>
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
            >
              note #work
            </Text>
          </Button>
          <Button
            onClick={actions.runPreset('note ship v0.4')}
            class={PRESET_CHIP}
          >
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
            >
              note ship v0.4
            </Text>
          </Button>
          <Button
            onClick={batch(
              actions.runPreset('gpt '),
              focus('preview-query'),
              snapToEnd('preview-query'),
            )}
            class={PRESET_CHIP}
          >
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#005cd4] dark:text-[#8ec4ff]"
            >
              gpt (ghost ⌃E)
            </Text>
          </Button>
          <Button
            onClick={actions.runPreset('gpt summarize')}
            class={PRESET_CHIP}
          >
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
            >
              gpt summarize
            </Text>
          </Button>
          <Button onClick={actions.runPreset('= 128 * 4')} class={PRESET_CHIP}>
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
            >
              = 128 * 4
            </Text>
          </Button>
          <Button
            onClick={actions.runPreset('#1e293b vs #ffffff')}
            class={PRESET_CHIP}
          >
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
            >
              #1e293b vs #fff
            </Text>
          </Button>
          <Button
            onClick={actions.runPreset('~/projects/spark/')}
            class={PRESET_CHIP}
          >
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
            >
              ~/spark/
            </Text>
          </Button>
          <Button onClick={actions.runPreset('sys ')} class={PRESET_CHIP}>
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
            >
              sys
            </Text>
          </Button>
          <Button onClick={actions.runPreset('wx')} class={PRESET_CHIP}>
            <Text
              style={{ fontFamily: geistMono }}
              class="text-[10px] text-[#1d2025] dark:text-[#d7dbe6]"
            >
              wx (pinyin)
            </Text>
          </Button>
        </Row>
      </Column>
    </Container>
  );
}
