import type { ContextMenuItem } from '../../lib/types';
import { wbPick, type WorkbenchLang } from './workbenchUx';

export interface ClipItem {
  key: string;
  kind: 'text' | 'image' | 'files';
  subtype: string;
  preview: string;
  text?: string;
  image_url?: string | null;
  image_path?: string;
  image_bytes?: number;
  files?: string[];
  ts: number;
  pinned: boolean;
  tag: string;
  note: string;
  source_app: string;
}

export interface ClipCounts {
  all: number;
  pinned: number;
  text: number;
  image: number;
  link: number;
  files: number;
  code: number;
  color: number;
  today: number;
}

export interface TagCount {
  tag: string;
  count: number;
}

export interface AppCount {
  app: string;
  count: number;
}

export interface ClipBoot {
  theme?: string;
  language?: string;
  lang?: string;
  focus_key?: string;
  total?: number;
  matched?: number;
  counts?: ClipCounts;
  capture_enabled?: boolean;
  items?: ClipItem[];
  tags?: TagCount[];
  apps?: AppCount[];
}

export interface ClipMutateRes {
  ok?: boolean;
  action?: string;
  key?: string;
  pinned?: boolean;
  count?: number;
  message?: string;
}

export const EMPTY_COUNTS: ClipCounts = {
  all: 0,
  pinned: 0,
  text: 0,
  image: 0,
  link: 0,
  files: 0,
  code: 0,
  color: 0,
  today: 0,
};

export function fmtClipTime(ts: number): string {
  if (!ts) return '-';
  const d = new Date(ts * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function composeClipFilterQuery(opts: {
  pinnedOnly: boolean;
  typeFilter: string;
  timeFilter: string;
  appFilter: string;
  tagFilter: string;
  query: string;
}): string {
  return [
    opts.pinnedOnly ? '@pin' : '',
    opts.typeFilter,
    opts.timeFilter,
    opts.appFilter ? `@app:${opts.appFilter}` : '',
    opts.tagFilter ? `#${opts.tagFilter}` : '',
    opts.query.trim(),
  ].filter(Boolean).join(' ');
}

export function buildClipContextMenu(
  it: ClipItem | null,
  deleteArmedKey: string,
  lang: WorkbenchLang = 'zh',
): ContextMenuItem[] {
  if (!it) return [];
  const list: ContextMenuItem[] = [
    {
      id: 'copy',
      label: it.kind === 'image'
        ? wbPick(lang, '复制图片到剪贴板', 'Copy image')
        : it.kind === 'files'
          ? wbPick(lang, '复制文件对象', 'Copy files')
          : wbPick(lang, '复制内容', 'Copy text'),
      shortcut: wbPick(lang, '双击', 'Enter'),
    },
    {
      id: 'paste',
      label: wbPick(lang, '贴回原窗口', 'Paste back'),
      shortcut: 'Ctrl+Enter',
    },
  ];
  if (it.kind === 'image' && it.image_path) {
    list.push({ id: 'copy_path', label: wbPick(lang, '复制图片路径', 'Copy image path') });
  } else if (it.kind === 'files') {
    list.push({ id: 'copy_path', label: wbPick(lang, '复制路径文本', 'Copy paths as text') });
  }
  list.push(
    { id: 'single', label: wbPick(lang, '合并单行复制', 'Copy as single line'), disabled: it.kind === 'image' },
    { id: 'translate', label: wbPick(lang, '发送到多源翻译', 'Send to Translator'), disabled: it.kind !== 'text' },
    { id: 'pin_desktop', label: wbPick(lang, '贴到桌面置顶', 'Pin to Desktop') },
    { id: 'pin', label: it.pinned ? wbPick(lang, '取消置顶', 'Unpin') : wbPick(lang, '置顶收藏', 'Pin item'), checked: it.pinned },
    { id: 'sep', label: '', separator: true },
    {
      id: 'delete',
      label: deleteArmedKey === it.key
        ? wbPick(lang, '再次点击确认删除', 'Click again to confirm')
        : wbPick(lang, '删除记录', 'Delete item'),
      danger: true,
    },
  );
  return list;
}
