import {
  Column,
  Container,
  type DrakiChild,
  type DrakiElement,
  Image,
  RichText,
  Row,
  Span,
  Text,
} from '@draki/core';
import { createProseComponents, type MdxComponents } from '@draki/mdx';
import { InfoIcon } from '@phosphor-icons/react/dist/ssr/Info';
import { LightbulbIcon } from '@phosphor-icons/react/dist/ssr/Lightbulb';
import { WarningCircleIcon } from '@phosphor-icons/react/dist/ssr/WarningCircle';
import { geist, geistMono } from '../../app/fonts.ts';

export type CalloutKind = 'info' | 'tip' | 'warning';

const DRAKI_HNODE_SYMBOL = Symbol.for('draki.hnode');
const DRAKI_FRAGMENT_SYMBOL = Symbol.for('draki.fragment');
const DRAKI_BINDING_SYMBOL = Symbol.for('draki.binding');
const DRAKI_MDX_EAGER_SYMBOL = Symbol.for('draki.mdx.eager');
const SPARK_LI_SYMBOL = Symbol.for('spark.help.li');

function markEager<T extends (...args: never[]) => unknown>(fn: T): T {
  Object.defineProperty(fn, DRAKI_MDX_EAGER_SYMBOL, {
    value: true,
    enumerable: false,
    configurable: true,
  });
  return fn;
}

function isWhitespaceOnly(item: unknown): boolean {
  return typeof item === 'string' && item.trim().length === 0;
}

function flattenChildren(input: unknown, out: unknown[] = []): unknown[] {
  if (input === null || input === undefined || typeof input === 'boolean') {
    return out;
  }
  if (Array.isArray(input)) {
    for (const item of input) flattenChildren(item, out);
    return out;
  }
  if (
    typeof input === 'object' &&
    input !== null &&
    (input as Record<symbol, unknown>)[DRAKI_FRAGMENT_SYMBOL] === true
  ) {
    flattenChildren((input as { children?: unknown }).children, out);
    return out;
  }
  out.push(input);
  return out;
}

function stripWhitespace(input: unknown): DrakiChild[] {
  return flattenChildren(input).filter(
    item => !isWhitespaceOnly(item),
  ) as DrakiChild[];
}

function isInlineRichChild(item: unknown): boolean {
  if (typeof item === 'string' || typeof item === 'number') return true;
  if (typeof item === 'object' && item !== null) {
    const rec = item as Record<string | symbol, unknown>;
    if (DRAKI_BINDING_SYMBOL in rec) return true;
    if (rec[DRAKI_HNODE_SYMBOL] === true && rec.tag === 'Span') return true;
  }
  return false;
}

function renderRichBody(
  rawChildren: unknown,
  textClass: string,
  alignX?: 'start' | 'center' | 'end',
): DrakiElement {
  const alignStyle = alignX ? { textAlign: alignX } : undefined;
  const flat = flattenChildren(rawChildren);
  if (flat.length === 0) {
    return (
      <RichText class={`w-full ${textClass}`} style={alignStyle}>
        {' '}
      </RichText>
    );
  }
  if (flat.every(isInlineRichChild)) {
    return (
      <RichText class={`w-full ${textClass}`} style={alignStyle}>
        {flat as DrakiChild}
      </RichText>
    );
  }
  const blocks: DrakiChild[] = [];
  let inlineBuf: unknown[] = [];
  const flush = () => {
    if (inlineBuf.length === 0 || inlineBuf.every(isWhitespaceOnly)) {
      inlineBuf = [];
      return;
    }
    blocks.push(
      <RichText class={`w-full ${textClass}`} style={alignStyle}>
        {inlineBuf as DrakiChild}
      </RichText>,
    );
    inlineBuf = [];
  };
  for (const item of flat) {
    if (isInlineRichChild(item)) {
      inlineBuf.push(item);
    } else {
      flush();
      if (!isWhitespaceOnly(item)) {
        blocks.push(item as DrakiChild);
      }
    }
  }
  flush();
  if (blocks.length === 1) return blocks[0] as DrakiElement;
  return <Column class="w-full min-w-0 gap-1.5">{blocks}</Column>;
}

function parseCellAlign(props: {
  style?: { textAlign?: string };
  align?: string;
}): 'start' | 'center' | 'end' | undefined {
  const raw = props.style?.textAlign ?? props.align;
  if (raw === 'center') return 'center';
  if (raw === 'right' || raw === 'end') return 'end';
  if (raw === 'left' || raw === 'start') return 'start';
  return undefined;
}

function renderWrappedListRow(
  marker: DrakiElement,
  contentChildren: unknown[],
  key?: number,
): DrakiElement {
  const nonEmpty = contentChildren.filter(c => !isWhitespaceOnly(c));
  const body = renderRichBody(
    nonEmpty,
    'text-sm leading-relaxed text-slate-700 dark:text-slate-300',
  );
  return (
    <Row key={key} class="w-full min-w-0 gap-2 items-start">
      {marker}
      <Column class="flex-1 min-w-0 gap-1.5">{body}</Column>
    </Row>
  );
}

export function Callout({
  kind = 'info',
  title,
  children,
}: {
  kind?: CalloutKind;
  title?: string;
  children?: DrakiChild;
}): DrakiElement {
  const styles: Record<
    CalloutKind,
    { box: string; titleCls: string; icon: DrakiElement }
  > = {
    info: {
      box: 'w-full px-3.5 py-3 rounded-xl bg-[#0059c5]/7 dark:bg-[#1e89fd]/12 border border-[#0059c5]/20 dark:border-[#1e89fd]/28',
      titleCls: 'text-[12px] font-semibold text-[#004aa8] dark:text-[#7dbaff]',
      icon: (
        <InfoIcon
          weight="fill"
          className="size-3.5 shrink-0 text-[#0059c5] dark:text-[#60a5fa]"
        />
      ),
    },
    tip: {
      box: 'w-full px-3.5 py-3 rounded-xl bg-[#1e8241]/8 dark:bg-[#27a453]/14 border border-[#1e8241]/22 dark:border-[#27a453]/30',
      titleCls: 'text-[12px] font-semibold text-[#136531] dark:text-[#7ce3a1]',
      icon: (
        <LightbulbIcon
          weight="fill"
          className="size-3.5 shrink-0 text-[#1e8241] dark:text-[#4ade80]"
        />
      ),
    },
    warning: {
      box: 'w-full px-3.5 py-3 rounded-xl bg-[#ed8100]/10 dark:bg-[#f59e0b]/12 border border-[#ed8100]/26 dark:border-[#f59e0b]/28',
      titleCls: 'text-[12px] font-semibold text-[#8a4b00] dark:text-[#fcd34d]',
      icon: (
        <WarningCircleIcon
          weight="fill"
          className="size-3.5 shrink-0 text-[#c46a00] dark:text-[#fbbf24]"
        />
      ),
    },
  };
  const s = styles[kind];
  const cleanChildren = stripWhitespace(children);
  return (
    <Container class={s.box}>
      <Column class="w-full min-w-0 gap-1.5">
        {title ? (
          <Row class="w-full gap-1.5 items-center">
            {s.icon}
            <Text style={{ fontFamily: geist }} class={s.titleCls}>
              {title}
            </Text>
          </Row>
        ) : null}
        <Column class="w-full min-w-0 gap-1.5">{cleanChildren}</Column>
      </Column>
    </Container>
  );
}

export function Kbd({ children }: { children?: DrakiChild }): DrakiElement {
  return (
    <Span
      class="font-mono text-[11px] font-semibold text-[#0d0e10] dark:text-[#f2f3f5] bg-[#e6ecf0] dark:bg-white/12 rounded"
      style={{ padding: '1px 5px', borderRadius: 4 }}
    >
      {children}
    </Span>
  );
}

export function sparkHelpProseComponents(): MdxComponents {
  return createProseComponents(
    {
      size: 'sm',
      color: 'slate',
      maxWidth: '',
      copyableCode: true,
      showLineNumbers: false,
    },
    {
      Callout,
      Kbd,
      blockquote: ({ children }: { children?: DrakiChild }) => {
        const clean = stripWhitespace(children);
        return (
          <Container class="w-full border-l-4 border-[#0059c5]/55 dark:border-[#60a5fa]/55 bg-[#f1f4f7]/80 dark:bg-white/5 pl-3.5 pr-3.5 py-2.5 rounded-r-lg">
            <Column class="w-full min-w-0 gap-1.5">{clean}</Column>
          </Container>
        );
      },
      li: markEager(({ children }: { children?: DrakiChild }) => {
        const flat = flattenChildren(children);
        const marker = (
          <Text class="shrink-0 text-sm leading-relaxed text-slate-400 dark:text-slate-500 font-bold">
            {'•'}
          </Text>
        );
        const row = renderWrappedListRow(marker, flat);
        Object.defineProperty(row, SPARK_LI_SYMBOL, {
          value: flat,
          enumerable: false,
          configurable: true,
        });
        return row;
      }),
      ul: markEager(({ children }: { children?: DrakiChild }) => {
        const clean = stripWhitespace(children);
        return <Column class="w-full min-w-0 pl-3 gap-1.5">{clean}</Column>;
      }),
      ol: markEager(
        ({
          start = 1,
          children,
        }: {
          start?: number;
          children?: DrakiChild;
        }) => {
          const clean = stripWhitespace(children);
          let index =
            typeof start === 'number' && Number.isFinite(start) ? start : 1;
          const items = clean.map((child, idx) => {
            const payload =
              typeof child === 'object' && child !== null
                ? (child as unknown as Record<symbol, unknown[]>)[
                    SPARK_LI_SYMBOL
                  ]
                : undefined;
            if (!payload) return child;
            const num = index++;
            const marker = (
              <Text class="shrink-0 text-sm leading-relaxed text-slate-500 dark:text-slate-400 font-medium">
                {`${num}.`}
              </Text>
            );
            return renderWrappedListRow(marker, payload, idx);
          });
          return <Column class="w-full min-w-0 pl-3 gap-1.5">{items}</Column>;
        },
      ),
      table: ({ children }: { children?: DrakiChild }) => {
        const clean = stripWhitespace(children);
        return (
          <Container class="w-full rounded-xl overflow-hidden bg-white/84 dark:bg-white/4 border border-[#151618]/10 dark:border-white/10">
            <Column class="w-full min-w-0">{clean}</Column>
          </Container>
        );
      },
      thead: ({ children }: { children?: DrakiChild }) => {
        const clean = stripWhitespace(children);
        return (
          <Container class="w-full bg-[#eef2f6]/90 dark:bg-white/6 border-b border-[#151618]/10 dark:border-white/10">
            <Column class="w-full min-w-0">{clean}</Column>
          </Container>
        );
      },
      tbody: ({ children }: { children?: DrakiChild }) => {
        const clean = stripWhitespace(children);
        const rows: DrakiChild[] = [];
        for (let i = 0; i < clean.length; i += 1) {
          const row = clean[i];
          rows.push(
            i < clean.length - 1 ? (
              <Container class="w-full border-b border-[#151618]/8 dark:border-white/8">
                {row}
              </Container>
            ) : (
              <Container class="w-full">{row}</Container>
            ),
          );
        }
        return <Column class="w-full min-w-0">{rows}</Column>;
      },
      tr: ({ children }: { children?: DrakiChild }) => {
        const clean = stripWhitespace(children);
        return <Row class="w-full min-w-0 items-start">{clean}</Row>;
      },
      th: (props: {
        children?: DrakiChild;
        style?: { textAlign?: string };
        align?: string;
      }) => {
        const align = parseCellAlign(props);
        return (
          <Container class="flex-1 min-w-0 px-3 py-2">
            {renderRichBody(
              props.children,
              'text-xs font-semibold text-slate-900 dark:text-slate-50',
              align,
            )}
          </Container>
        );
      },
      td: (props: {
        children?: DrakiChild;
        style?: { textAlign?: string };
        align?: string;
      }) => {
        const align = parseCellAlign(props);
        return (
          <Container class="flex-1 min-w-0 px-3 py-2">
            {renderRichBody(
              props.children,
              'text-[12px] leading-relaxed text-slate-700 dark:text-slate-300',
              align,
            )}
          </Container>
        );
      },
      img: ({ src, alt }: { src?: string; alt?: string }) => {
        if (!src || src.startsWith('http://') || src.startsWith('https://')) {
          return (
            <Container class="w-full px-3 py-2 rounded-lg border border-slate-200 dark:border-slate-800">
              <Text class="text-xs text-slate-500 dark:text-slate-400">
                {alt ?? src ?? '[image]'}
              </Text>
            </Container>
          );
        }
        return (
          <Container class="w-full rounded-xl overflow-hidden border border-[#151618]/12 dark:border-white/12 bg-[#0d0f13]">
            <Image src={src} contentFit="contain" class="w-full h-[112px]" />
          </Container>
        );
      },
    },
  );
}

export const HELP_FONT = geist;
export const HELP_MONO = geistMono;
