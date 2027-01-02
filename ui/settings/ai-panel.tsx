import {
  type BoolExpr,
  Button,
  Column,
  Container,
  type EventHandler,
  type ListExpr,
  Row,
  Spacer,
  type StrInput,
  Text,
} from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import {
  CheckCircleIcon,
  KeyIcon,
  PencilSimpleIcon,
  TrashIcon,
} from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { type SparkI18nHandle, useSparkI18n } from '../../app/i18n.ts';
import { chip, helpButton } from './bits';
import { CARD, FIELD, HINT, MUTED, SEG, SEG_TRACK, TITLE } from './styles';

type StrChange = (value: string) => unknown;

export interface AiCustomCommandItem {
  id: string;
  name: string;
  keyword: string;
  system_prompt: string;
  user_prompt_template: string;
}

export const AI_PROVIDER_OPTIONS = [
  { id: 'openai', label: 'OpenAI' },
  { id: 'anthropic', label: 'Anthropic' },
  { id: 'gemini', label: 'Gemini' },
  { id: 'openrouter', label: 'OpenRouter' },
  { id: 'ollama', label: 'Ollama' },
  { id: 'openai_compatible', label: 'OpenAI-Compatible' },
] as const;

export interface AiSettingsPanelProps {
  provider: { eq: (value: string) => BoolExpr };
  baseUrl: StrInput;
  modelName: StrInput;
  apiKeyDraft: StrInput;
  apiKeySaved: BoolExpr;
  apiKeyMasked: StrInput;
  keychainSlot: StrInput;
  connectionStatus: { isEmpty: () => BoolExpr } & StrInput;
  commandId: { isEmpty: () => BoolExpr };
  commandName: StrInput;
  commandKeyword: StrInput;
  commandSystemPrompt: StrInput;
  commandTemplate: StrInput;
  customCommands: ListExpr<AiCustomCommandItem>;
  onSelectProvider: (provider: string) => EventHandler;
  onChangeBaseUrl: StrChange;
  onChangeModelName: StrChange;
  onChangeApiKeyDraft: StrChange;
  onSaveConfig: EventHandler;
  onSaveApiKey: EventHandler;
  onClearApiKey: EventHandler;
  onTestConnection: EventHandler;
  onChangeCommandName: StrChange;
  onChangeCommandKeyword: StrChange;
  onChangeCommandSystemPrompt: StrChange;
  onChangeCommandTemplate: StrChange;
  onAppendCommandToken: (token: string) => EventHandler;
  onSaveCommand: EventHandler;
  onClearCommandDraft: EventHandler;
  onEditCommand: (id: string) => EventHandler;
  onDeleteCommand: (id: string) => EventHandler;
  onOpenHelp?: EventHandler;
}

const ICON_BTN =
  'w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8';
const LIST_BOX =
  'w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10';

const hint = (label: unknown, mono = false, tid?: string) => (
  <Text
    data-testid={tid}
    style={{ fontFamily: mono ? geistMono : geist }}
    class={HINT}
  >
    {label}
  </Text>
);

const txtIn = (
  id: string,
  value: StrInput,
  onChange: StrChange,
  secure?: boolean,
) => (
  <KitInput
    id={id}
    data-testid={`spark-${id}`}
    value={value}
    onChange={onChange}
    secure={secure}
    className={FIELD}
  />
);

const btn = (id: string, pri: boolean, lbl: unknown, fn: EventHandler) => (
  <KitButton
    data-testid={id}
    variant={pri ? 'primary' : 'glass'}
    size="sm"
    className="shrink-0"
    onClick={fn}
  >
    <Text
      style={{ fontFamily: geist }}
      class={`text-[12px] font-medium${pri ? ' text-white' : ''}`}
    >
      {lbl}
    </Text>
  </KitButton>
);

function providerAndKeyCard(
  p: AiSettingsPanelProps,
  t: SparkI18nHandle['t'],
) {
  const { apiKeyDraft: k, onChangeApiKeyDraft: setK } = p;
  return (
    <Container class={CARD}>
      <Column class="w-full gap-3">
        <Row class="w-full gap-2 items-center">
          <Text
            style={{ fontFamily: geist }}
            class={`${TITLE} flex-1 truncate`}
          >
            {t('settings.aiTitle')}
          </Text>
          {p.onOpenHelp &&
            helpButton(
              'spark-ai-help-btn',
              t('settings.nav.help'),
              p.onOpenHelp,
            )}
        </Row>
        <Container class={`${SEG_TRACK} w-full`}>
          <Row class="w-full gap-1 items-center flex-wrap">
            {AI_PROVIDER_OPTIONS.map(o => (
              <Button
                key={o.id}
                data-testid={`spark-ai-provider-${o.id}`}
                data-active={p.provider.eq(o.id)}
                class={SEG}
                onClick={p.onSelectProvider(o.id)}
              >
                <Text
                  style={{ fontFamily: geist }}
                  class="text-[11px] font-medium"
                >
                  {o.label}
                </Text>
              </Button>
            ))}
          </Row>
        </Container>
        <Row class="w-full gap-3">
          <Column class="flex-1 min-w-0 gap-1.5">
            {hint(t('settings.aiBaseUrl'))}
            {txtIn('ai-base-url', p.baseUrl, p.onChangeBaseUrl)}
          </Column>
          <Column class="w-[210px] shrink-0 gap-1.5">
            {hint(t('settings.aiModel'))}
            {txtIn('ai-model', p.modelName, p.onChangeModelName)}
          </Column>
        </Row>
        <Column class="w-full gap-1.5 pt-1 border-t border-[#151618]/8 dark:border-white/8">
          <Row class="w-full gap-2 items-center pt-1">
            <KeyIcon className={`size-3.5 shrink-0 ${MUTED}`} />
            {hint(p.keychainSlot, true)}
            <Spacer />
            {p.apiKeySaved.branch(
              <Row class="shrink-0 gap-1.5 items-center">
                <CheckCircleIcon
                  weight="fill"
                  className="size-3.5 text-[#1e8241]"
                />
                <Text
                  data-testid="spark-ai-key-status"
                  style={{ fontFamily: geistMono }}
                  class="text-[11px] text-[#1e8241]"
                >
                  {p.apiKeyMasked}
                </Text>
              </Row>,
              hint(t('settings.aiNoKey'), false, 'spark-ai-key-empty'),
            )}
          </Row>
          <Row class="w-full gap-2 items-center">
            <Container class="flex-1 min-w-0">
              {txtIn('ai-api-key-input', k, setK, true)}
            </Container>
            {btn(
              'spark-ai-save-key',
              true,
              t('settings.sync.save'),
              p.onSaveApiKey,
            )}
            {btn(
              'spark-ai-clear-key',
              false,
              t('settings.snippets.clear'),
              p.onClearApiKey,
            )}
          </Row>
        </Column>
        <Row class="w-full gap-2.5 pt-0.5 items-center">
          {btn(
            'spark-ai-save-config',
            true,
            t('settings.sync.save'),
            p.onSaveConfig,
          )}
          {btn(
            'spark-ai-test-connection',
            false,
            t('settings.sync.test'),
            p.onTestConnection,
          )}
          <Spacer />
          {hint('ai.json', true)}
        </Row>
        {p.connectionStatus
          .isEmpty()
          .not()
          .branch(
            hint(p.connectionStatus, false, 'spark-ai-connection-status'),
          )}
      </Column>
    </Container>
  );
}

function cmdRow(c: AiCustomCommandItem, p: AiSettingsPanelProps) {
  return (
    <Container class="w-full px-4 py-3 border-t border-[#151618]/8 dark:border-white/8">
      <Row class="w-full gap-3 items-center">
        <Column class="flex-1 min-w-0 gap-1">
          <Row class="w-full gap-2 items-center">
            <Text
              data-testid="spark-ai-custom-command-name"
              style={{ fontFamily: geist }}
              class={`${TITLE} truncate`}
            >
              {c.name}
            </Text>
            {hint(c.keyword, true)}
          </Row>
          {hint(c.user_prompt_template, true)}
        </Column>
        <Button
          aria-label="Edit"
          class={ICON_BTN}
          onClick={p.onEditCommand(c.id)}
        >
          <PencilSimpleIcon className={`size-3.5 ${MUTED}`} />
        </Button>
        <Button
          aria-label="Delete"
          class={ICON_BTN}
          onClick={p.onDeleteCommand(c.id)}
        >
          <TrashIcon className="size-3.5 text-[#9f403d]" />
        </Button>
      </Row>
    </Container>
  );
}

export function AiSettingsPanel(p: AiSettingsPanelProps) {
  const { t } = useSparkI18n();
  const { commandSystemPrompt: sys, onChangeCommandSystemPrompt: setSys } = p;
  return (
    <Column data-testid="spark-ai-settings-panel" class="w-full gap-3.5">
      {providerAndKeyCard(p, t)}
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Row class="w-full items-center">
            <Text style={{ fontFamily: geist }} class={TITLE}>
              {p.commandId
                .isEmpty()
                .branch(
                  t('settings.aiCommands'),
                  t('settings.aiEditCommand'),
                )}
            </Text>
            <Spacer />
            <Button
              class="px-2 py-0.5 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
              onClick={p.onClearCommandDraft}
            >
              {hint(t('settings.snippets.clear'))}
            </Button>
          </Row>
          <Row class="w-full gap-3">
            <Column class="flex-1 min-w-0 gap-1.5">
              {hint(t('settings.quicklinks.name'))}
              {txtIn('ai-nm', p.commandName, p.onChangeCommandName)}
            </Column>
            <Column class="w-[160px] shrink-0 gap-1.5">
              {hint(t('settings.quicklinks.keyword'))}
              {txtIn('ai-kw', p.commandKeyword, p.onChangeCommandKeyword)}
            </Column>
          </Row>
          <Column class="w-full gap-1.5">
            {hint(t('settings.aiSystemPrompt'))}
            {txtIn('ai-sys', sys, setSys)}
          </Column>
          <Column class="w-full gap-1.5">
            {hint(t('settings.aiPromptTemplate'))}
            {txtIn('ai-tpl', p.commandTemplate, p.onChangeCommandTemplate)}
          </Column>
          <Row class="w-full gap-2 items-center">
            <Row class="gap-1.5 items-center">
              {['{input}', '{selection}', '{clipboard}'].map(tok =>
                chip(tok, p.onAppendCommandToken(tok)),
              )}
            </Row>
            <Spacer />
            {btn(
              'spark-ai-save-command',
              true,
              t('settings.sync.save'),
              p.onSaveCommand,
            )}
          </Row>
        </Column>
      </Container>
      {p.customCommands.isEmpty().branch(
        hint(t('settings.aiPresetsHint')),
        <Container class={LIST_BOX}>
          <Column class="w-full">
            {p.customCommands.each(c => cmdRow(c, p), { key: c => c.id })}
          </Column>
        </Container>,
      )}
    </Column>
  );
}
