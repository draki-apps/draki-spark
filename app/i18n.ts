import { defineCatalog } from '@draki/i18n';
import { en } from '../ui/i18n/en.ts';
import { zhCN } from '../ui/i18n/zh.ts';

export type SparkLocale = 'en' | 'zh-CN';

export const SPARK_CATALOG = defineCatalog(
  {
    en,
    'zh-CN': zhCN,
  },
  { defaultLocale: 'en' },
);
