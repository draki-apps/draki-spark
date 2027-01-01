/// <reference types="@draki/mdx/types" />

declare module '*.mdx' {
  import type { DrakiElement } from '@draki/core';
  import type { MdxComponents } from '@draki/mdx';

  export interface HelpDocFrontmatter {
    id?: string;
    title?: string;
    trigger?: string;
    category?: 'feature' | 'core' | 'wasm';
    summary?: string;
    [key: string]: unknown;
  }

  export const frontmatter: HelpDocFrontmatter | undefined;

  export default function MDXContent(props?: {
    components?: MdxComponents;
  }): DrakiElement;
}
