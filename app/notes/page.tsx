import {
  Column,
  Container,
  Row,
  Spacer,
  Stack,
  Text,
  useWindowTitle,
} from '@draki/core';
import { GpuiGlass } from '@draki/gpui-core';
import { KitButton, KitDialog } from '@draki/gpui-kit';
import { useNotesShortcuts } from '../../ui/notes/shortcuts';
import { NotesSidebar } from '../../ui/notes/sidebar';
import { NotesStatusBar } from '../../ui/notes/status-bar';
import { NOTES_SHELL } from '../../ui/notes/styles';
import { NotesToolbar } from '../../ui/notes/toolbar';
import { NotesWorkspace } from '../../ui/notes/workspace';
import { geist } from '../fonts.ts';
import { createSparkI18n, SparkI18nProvider } from '../i18n.ts';
import { actions, model } from './.draki/page.gen';

export default function NotesPage() {
  useWindowTitle('Spark Notes');
  useNotesShortcuts();
  const { t } = createSparkI18n(model.effective_locale);

  return (
    <SparkI18nProvider locale={model.effective_locale}>
      <Stack class="w-full h-full">
        <Container class="w-full h-full" style={{ fontFamily: geist }}>
          <GpuiGlass
            variant="sheet"
            data-testid="spark-notes-window"
            class={NOTES_SHELL}
          >
            <Row class="w-full h-full">
              <NotesSidebar />
              <Column class="flex-1 min-w-0 h-full">
                <NotesToolbar />
                <NotesWorkspace />
                <NotesStatusBar />
              </Column>
            </Row>
          </GpuiGlass>
        </Container>

        <KitDialog
          open={model.confirming_delete}
          onClose={actions.cancelDelete}
          title={t('notes.deleteConfirmTitle')}
          description={t('notes.deleteConfirmDescription')}
          data-testid="spark-notes-delete-dialog"
          footer={
            <Row class="w-full gap-2 items-center">
              <Spacer />
              <KitButton
                variant="glass"
                size="sm"
                data-testid="spark-notes-delete-cancel"
                onClick={actions.cancelDelete}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium"
                >
                  {t('notes.deleteCancelAction')}
                </Text>
              </KitButton>
              <KitButton
                variant="destructive"
                size="sm"
                data-testid="spark-notes-delete-confirm"
                onClick={actions.confirmDelete}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[12px] font-medium text-white"
                >
                  {t('notes.deleteConfirmAction')}
                </Text>
              </KitButton>
            </Row>
          }
        />
      </Stack>
    </SparkI18nProvider>
  );
}
