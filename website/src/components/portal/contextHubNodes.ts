import type { ContextProviderCard } from '../../data/site';

export type HubNode = {
  id: ContextProviderCard['id'];
  label: string;
  sub: string;
  labelZh: string;
  subZh: string;
  desktop: { x: number; y: number; path: string };
  mobile: { x: number; y: number; path: string };
};

export const HUB_NODES: HubNode[] = [
  {
    id: 'finder',
    label: 'Finder & Files',
    sub: 'Multi-select',
    labelZh: '访达与文件',
    subZh: '多选文件',
    desktop: { x: 24, y: 34, path: 'M 214 68 C 296 68, 304 166, 378 166' },
    mobile: { x: 18, y: 18, path: 'M 94 74 C 94 128, 150 132, 150 176' },
  },
  {
    id: 'browser',
    label: 'Live Browser',
    sub: 'Active URL',
    labelZh: '活动浏览器',
    subZh: '当前网页地址',
    desktop: { x: 24, y: 122, path: 'M 214 156 C 288 156, 304 186, 378 186' },
    mobile: { x: 186, y: 18, path: 'M 266 74 C 266 128, 210 132, 210 176' },
  },
  {
    id: 'terminal',
    label: 'Terminal',
    sub: 'Live cwd',
    labelZh: '终端窗口',
    subZh: '实时工作目录',
    desktop: { x: 24, y: 210, path: 'M 214 244 C 288 244, 304 206, 378 206' },
    mobile: { x: 18, y: 92, path: 'M 94 148 C 94 168, 162 162, 162 176' },
  },
  {
    id: 'editor',
    label: 'Code Editors',
    sub: 'Workspace',
    labelZh: '代码编辑器',
    subZh: '活动工作区',
    desktop: { x: 24, y: 298, path: 'M 214 332 C 296 332, 304 226, 378 226' },
    mobile: { x: 186, y: 92, path: 'M 266 148 C 266 168, 198 162, 198 176' },
  },
];
