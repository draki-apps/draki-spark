import { fontsource } from '@draki/core';

export const geist = fontsource('@fontsource/geist', {
  weights: [400, 500, 600, 700],
  subsets: ['latin', 'latin-ext', 'cyrillic', 'cyrillic-ext', 'vietnamese'],
});

export const geistMono = fontsource('@fontsource/geist-mono', {
  weights: [400, 500, 600, 700],
  subsets: [
    'latin',
    'latin-ext',
    'cyrillic',
    'cyrillic-ext',
    'vietnamese',
    'symbols2',
  ],
});
