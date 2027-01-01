import react from '@astrojs/react';
import starlight from '@astrojs/starlight';
import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'astro/config';

const siteUrl = process.env.SITE_URL?.trim() || 'https://draki-apps.github.io';
const basePath =
  process.env.BASE_PATH !== undefined ? process.env.BASE_PATH.trim() : '/spark';

export default defineConfig({
  site: siteUrl,
  base: basePath || undefined,
  integrations: [
    starlight({
      title: 'Spark',
      description:
        'Fast, minimalist Spotlight-class desktop launcher built with Draki & native GPUI for macOS, Linux, and Windows.',
      favicon: '/favicon.svg',
      defaultLocale: 'root',
      locales: {
        root: {
          label: 'English',
          lang: 'en',
        },
      },
      editLink: {
        baseUrl: 'https://github.com/draki-apps/spark/edit/main/website/',
      },
      customCss: ['./src/styles/starlight.css'],
      components: {
        ThemeProvider: './src/components/docs/DocsThemeProvider.astro',
        SiteTitle: './src/components/docs/DocsSiteTitle.astro',
        SocialIcons: './src/components/docs/DocsHeaderLinks.astro',
      },
      sidebar: [
        {
          label: 'Overview',
          slug: 'docs',
        },
        {
          label: 'Getting Started',
          items: [
            {
              label: 'Install & Platform Setup',
              slug: 'docs/getting-started/install',
            },
            {
              label: 'Keyboard Flow & Vim Leap',
              slug: 'docs/getting-started/shortcuts',
            },
          ],
        },
        {
          label: 'Capabilities',
          items: [
            {
              label: 'Files, Rich Preview & Archives',
              slug: 'docs/features/files-and-preview',
            },
            {
              label: 'Context Providers',
              slug: 'docs/features/context-providers',
            },
            { label: 'Built-in & WASM Plugins', slug: 'docs/features/plugins' },
            {
              label: 'Sync, TOTP Vault & Security',
              slug: 'docs/features/sync-and-security',
            },
          ],
        },
        {
          label: 'WebAssembly Preview',
          items: [
            { label: 'GPUI 0.3 Browser Sandbox', slug: 'docs/web-preview' },
          ],
        },
      ],
    }),
    react(),
  ],
  vite: {
    plugins: [tailwindcss()],
  },
});
