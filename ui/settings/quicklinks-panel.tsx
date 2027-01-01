import { Button, Column, Container, Row, Spacer, Text } from '@draki/core';
import { KitButton, KitInput } from '@draki/gpui-kit';
import { PencilSimpleIcon, TrashIcon } from '@phosphor-icons/react/ssr';
import { geist, geistMono } from '../../app/fonts.ts';
import { actions, model } from '../../app/settings/.draki/page.gen';
import { chip, helpButton } from './bits';
import { CARD, FIELD, HINT, MUTED, TITLE } from './styles';

type Tx = (english: string, chinese: string) => unknown;

export function QuicklinksPanel({ tx }: { tx: Tx }) {
  return (
    <Column class="w-full gap-3.5">
      <Container class={CARD}>
        <Column class="w-full gap-3">
          <Row class="w-full items-center">
            {model.quicklink_id.isEmpty().branch(
              <Text style={{ fontFamily: geist }} class={TITLE}>
                {tx('New Quicklink', '新建快速链接')}
              </Text>,
              <Text style={{ fontFamily: geist }} class={TITLE}>
                {tx('Edit Quicklink', '编辑快速链接')}
              </Text>,
            )}
            <Spacer />
            <Button
              class="px-2 py-0.5 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
              onClick={actions.clearQuicklinkDraft}
            >
              <Text style={{ fontFamily: geist }} class={HINT}>
                {tx('Clear', '清空')}
              </Text>
            </Button>
          </Row>
          <Row class="w-full gap-3">
            <Column class="flex-1 min-w-0 gap-1.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {tx('Name', '名称')}
              </Text>
              <KitInput
                id="quicklink-name"
                value={model.quicklink_name}
                onChange={actions.setQuicklinkName}
                className={FIELD}
              />
            </Column>
            <Column class="flex-1 min-w-0 gap-1.5">
              <Text style={{ fontFamily: geist }} class={HINT}>
                {tx('Keyword', '关键词')}
              </Text>
              <KitInput
                id="quicklink-keyword"
                value={model.quicklink_keyword}
                onChange={actions.setQuicklinkKeyword}
                className={FIELD}
              />
            </Column>
          </Row>
          <Column class="w-full gap-1.5">
            <Text style={{ fontFamily: geist }} class={HINT}>
              {tx('URL Template', 'URL 模板')}
            </Text>
            <KitInput
              id="quicklink-url"
              placeholder="https://example.com/search?q={query}"
              value={model.quicklink_url}
              onChange={actions.setQuicklinkUrl}
              className={FIELD}
            />
          </Column>
          <Row class="w-full gap-2 items-center">
            <Row class="gap-1.5 items-center">
              {chip('{query}', actions.appendQuicklinkToken('{query}'))}
              {chip('{raw_query}', actions.appendQuicklinkToken('{raw_query}'))}
            </Row>
            <Spacer />
            <KitButton
              variant="primary"
              size="sm"
              className="shrink-0"
              onClick={actions.saveQuicklink}
            >
              <Text
                style={{ fontFamily: geist }}
                class="text-[12px] font-medium text-white"
              >
                {tx('Save Quicklink', '保存快速链接')}
              </Text>
            </KitButton>
          </Row>
        </Column>
      </Container>
      <Row class="w-full px-1 gap-2 items-center">
        <Text style={{ fontFamily: geist }} class={HINT}>
          {tx('Saved to quicklinks.json', '已保存到 quicklinks.json')}
        </Text>
        <Spacer />
        {helpButton(
          'spark-quicklinks-help-btn',
          tx('Help', '帮助'),
          actions.openHelp('quicklinks'),
        )}
        <KitButton
          variant="glass"
          size="sm"
          onClick={actions.openQuicklinksFile}
        >
          <Text style={{ fontFamily: geist }} class="text-[12px] font-medium">
            {tx('Open JSON', '打开 JSON')}
          </Text>
        </KitButton>
      </Row>
      {model.quicklinks.isEmpty().branch(
        <Text style={{ fontFamily: geist }} class={HINT}>
          {tx('No quicklinks yet', '还没有快速链接')}
        </Text>,
        <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/5 border border-[#151618]/8 dark:border-white/10">
          <Column class="w-full">
            {model.quicklinks.each(
              link => (
                <Container class="w-full px-4 py-3 border-t border-[#151618]/8 dark:border-white/8">
                  <Row class="w-full gap-3 items-center">
                    <Column class="flex-1 min-w-0 gap-1">
                      <Text
                        data-testid="spark-settings-quicklink-name"
                        style={{ fontFamily: geist }}
                        class={`${TITLE} truncate`}
                      >
                        {link.name}
                      </Text>
                      <Text
                        style={{ fontFamily: geistMono }}
                        class={`${HINT} truncate`}
                      >
                        {link.keyword}
                      </Text>
                      <Text
                        style={{ fontFamily: geistMono }}
                        class={`${HINT} truncate`}
                      >
                        {link.url_template}
                      </Text>
                    </Column>
                    <Button
                      class="w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
                      onClick={actions.editQuicklink(link.id)}
                    >
                      <PencilSimpleIcon className={`size-3.5 ${MUTED}`} />
                    </Button>
                    <Button
                      class="w-7 h-7 shrink-0 rounded-md hover:bg-black/5 dark:hover:bg-white/8"
                      onClick={actions.deleteQuicklink(link.id)}
                    >
                      <TrashIcon className="size-3.5 text-[#9f403d]" />
                    </Button>
                  </Row>
                </Container>
              ),
              { key: link => link.id },
            )}
          </Column>
        </Container>,
      )}
    </Column>
  );
}
