import {
  createContext,
  type DrakiChild,
  type LocalActionBinding,
  makeStrExpr,
  type NumExpr,
  pluginEffect,
  type RawComponentNode,
  StaticEvalError,
  type StrExpr,
  type StrInput,
  useContext,
} from '@draki/core';
import { jsx } from '@draki/core/jsx-runtime';
import {
  buildFallbackChain,
  canonicalizeLocale,
  defineCatalog,
  type IcuToken,
  parseIcuTemplate,
} from '@draki/i18n';
import en from '../locales/en.json';
import zhCN from '../locales/zh-CN.json';

export const SPARK_CATALOG = defineCatalog(
  {
    en,
    'zh-CN': zhCN,
  },
  { defaultLocale: 'en' },
);

export type SparkLocale = (typeof SPARK_CATALOG.locales)[number];
export type SparkI18nKey = (typeof SPARK_CATALOG.keys)[number];
export type SparkParamValue = string | number | boolean | StrExpr | NumExpr;
export type SparkI18nParams = Readonly<Record<string, SparkParamValue>>;

export interface SparkI18nHandle {
  readonly locale: StrExpr;
  readonly locales: readonly SparkLocale[];
  readonly defaultLocale: SparkLocale;
  t(key: SparkI18nKey, params?: SparkI18nParams): StrExpr;
  pick(values: Readonly<Record<SparkLocale, StrInput>>): StrExpr;
  setLocale(nextLocale: SparkLocale | (string & {})): LocalActionBinding;
}

const SparkI18nContext = createContext<SparkI18nHandle | null>(null);

function isNumExpr(value: SparkParamValue): value is NumExpr {
  return (
    typeof value === 'object' &&
    value !== null &&
    'format' in value &&
    typeof value.format === 'function'
  );
}

function isStrExpr(value: SparkParamValue): value is StrExpr {
  return (
    typeof value === 'object' &&
    value !== null &&
    'concat' in value &&
    typeof value.concat === 'function'
  );
}

function literalStrExpr(value: string): StrExpr {
  return makeStrExpr({ kind: 'literal_string', value });
}

function appendSegment(acc: StrInput, next: StrInput): StrInput {
  if (next === '') return acc;
  if (acc === '') return next;
  if (typeof acc === 'string' && typeof next === 'string') {
    return acc + next;
  }
  const lhs = typeof acc === 'string' ? literalStrExpr(acc) : acc;
  return lhs.concat(next);
}

function compileTemplateTokens(
  tokens: readonly IcuToken[],
  params?: SparkI18nParams,
): StrInput {
  let acc: StrInput = '';
  for (const token of tokens) {
    if (token.kind === 'literal') {
      acc = appendSegment(acc, token.value);
    } else if (token.kind === 'variable') {
      const raw = params?.[token.name];
      if (raw === undefined) {
        acc = appendSegment(acc, `{${token.name}}`);
      } else if (
        typeof raw === 'string' ||
        typeof raw === 'number' ||
        typeof raw === 'boolean'
      ) {
        acc = appendSegment(acc, String(raw));
      } else if (isNumExpr(raw)) {
        acc = appendSegment(acc, raw.format());
      } else if (isStrExpr(raw)) {
        acc = appendSegment(acc, raw);
      }
    } else {
      throw new StaticEvalError(
        `Unsupported dynamic ICU block "${token.kind}" in compileTemplateTokens; use runtime I18nEngine formatting.`,
      );
    }
  }
  return acc;
}

function resolveLocaleTemplate(locale: string, key: string): string {
  const chain = buildFallbackChain(locale, SPARK_CATALOG.defaultLocale);
  const messages = SPARK_CATALOG.messages as Record<
    string,
    Readonly<Record<string, string>>
  >;
  for (const candidate of chain) {
    const dict = messages[candidate];
    if (dict && Object.hasOwn(dict, key)) {
      return dict[key];
    }
  }
  return key;
}

export function createSparkI18n(locale: StrExpr): SparkI18nHandle {
  const defaultLocale = SPARK_CATALOG.defaultLocale;
  const nonDefaultLocales = SPARK_CATALOG.locales.filter(
    loc => loc !== defaultLocale,
  );

  const pick = (values: Readonly<Record<SparkLocale, StrInput>>): StrExpr => {
    let acc: StrInput = values[defaultLocale];
    const allIdenticalStrings =
      typeof acc === 'string' &&
      nonDefaultLocales.every(loc => values[loc] === acc);
    if (allIdenticalStrings && typeof acc === 'string') {
      return literalStrExpr(acc);
    }
    for (let i = nonDefaultLocales.length - 1; i >= 0; i -= 1) {
      const loc = nonDefaultLocales[i];
      acc = locale.eq(loc).select(values[loc], acc);
    }
    return typeof acc === 'string' ? literalStrExpr(acc) : acc;
  };

  const t = (key: SparkI18nKey, params?: SparkI18nParams): StrExpr => {
    if (!SPARK_CATALOG.keys.includes(key)) {
      throw new StaticEvalError(
        `Unknown Spark i18n key "${key}". Define it in locales/en.json and locales/zh-CN.json.`,
      );
    }
    const perLocale = {} as Record<SparkLocale, StrInput>;
    for (const loc of SPARK_CATALOG.locales) {
      const tpl = resolveLocaleTemplate(loc, key);
      perLocale[loc] = compileTemplateTokens(parseIcuTemplate(tpl), params);
    }
    return pick(perLocale);
  };

  const setLocale = (
    nextLocale: SparkLocale | (string & {}),
  ): LocalActionBinding => {
    const canonical = canonicalizeLocale(nextLocale);
    return pluginEffect('i18n', 'set_locale', [canonical]);
  };

  return Object.freeze({
    locale,
    locales: SPARK_CATALOG.locales,
    defaultLocale,
    t,
    pick,
    setLocale,
  });
}

export function SparkI18nProvider({
  locale,
  children,
}: {
  locale: StrExpr;
  children?: DrakiChild;
}): RawComponentNode {
  const handle = createSparkI18n(locale);
  return jsx(SparkI18nContext.Provider, {
    value: handle,
    children,
  }) as RawComponentNode;
}

export function useSparkI18n(): SparkI18nHandle {
  const ctx = useContext(SparkI18nContext);
  if (!ctx) {
    throw new StaticEvalError(
      'useSparkI18n() must be called inside a <SparkI18nProvider>.',
    );
  }
  return ctx;
}
