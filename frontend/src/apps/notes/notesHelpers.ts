import { postHost } from '../../lib/ipc';
import type { ContextMenuItem } from '../../lib/types';
import type { NoteItem } from './types';

export interface SaveSnapshot {
  file_name: string;
  title: string;
  body: string;
  tags: string[];
  pinned: boolean;
}

export function buildSaveSnapshot(
  current: NoteItem | null,
  titleDraft: string,
  bodyDraft: string,
  tagsDraft: string[],
): SaveSnapshot | null {
  if (!current || current.archived) return null;
  return {
    file_name: current.file_name,
    title: titleDraft.trim() || '未命名备忘',
    body: bodyDraft,
    tags: [...tagsDraft],
    pinned: current.pinned,
  };
}

export function findNoteByTarget(notes: NoteItem[], cleanTarget: string): NoteItem | undefined {
  const low = cleanTarget.toLowerCase();
  return notes.find(
    (n) => n.file_name.toLowerCase() === low || n.title.toLowerCase() === low,
  );
}

export function relTime(ts: number): string {
  if (!ts) return '-';
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (diff < 60) return '刚刚';
  if (diff < 3600) return `${Math.floor(diff / 60)}分前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}小时前`;
  const d = new Date(ts * 1000);
  return `${d.getMonth() + 1}-${d.getDate()}`;
}

export function buildNoteContextMenu(
  item: NoteItem | null,
  deleteArmedFile: string,
): ContextMenuItem[] {
  if (!item) return [];
  return [
    { id: 'paste', label: '复制并贴回原窗口' },
    { id: 'copy', label: '仅复制 Markdown' },
    { id: 'pin', label: item.pinned ? '取消置顶' : '置顶备忘', checked: item.pinned, disabled: item.archived },
    { id: 'open', label: '用系统默认程序打开' },
    { id: 'archive', label: item.archived ? '从归档恢复' : '移入归档箱' },
    { id: 'sep', label: '', separator: true },
    { id: 'delete', label: deleteArmedFile === item.file_name ? '再次点击确认删除' : '永久删除', danger: true },
  ];
}

export function dispatchNoteCtxAction(
  id: string,
  it: NoteItem | null,
  acts: {
    onToast: (m: string) => void;
    onTogglePin: (file: string) => void;
    onArchiveOrRestore: (it: NoteItem) => void;
    onDelete: (it: NoteItem) => void;
  },
) {
  if (!it) return;
  if (id === 'paste') postHost({ cmd: 'copy_and_paste', text: it.body });
  else if (id === 'copy') { postHost({ cmd: 'copy_text', text: it.body }); acts.onToast('✓ 已复制 Markdown'); }
  else if (id === 'pin') acts.onTogglePin(it.file_name);
  else if (id === 'open') postHost({ cmd: 'open_path', path: it.path });
  else if (id === 'archive') acts.onArchiveOrRestore(it);
  else if (id === 'delete') acts.onDelete(it);
}

export function handleNotesKeydown(
  e: KeyboardEvent,
  ctx: {
    notes: NoteItem[];
    selectedFile: string;
    focusSearch: () => void;
    onCreate: () => void;
    onSave: () => void;
    onToggleTopmost: () => void;
    onSelect: (file: string) => void;
    onClose: () => void;
  },
) {
  const tag = (e.target as HTMLElement | null)?.tagName;
  const inEditor = tag === 'TEXTAREA' || tag === 'INPUT';
  if (e.ctrlKey && e.key.toLowerCase() === 'n') { e.preventDefault(); ctx.onCreate(); }
  else if (e.ctrlKey && e.key.toLowerCase() === 's') { e.preventDefault(); ctx.onSave(); }
  else if (e.ctrlKey && e.key.toLowerCase() === 'f') { e.preventDefault(); ctx.focusSearch(); }
  else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 't') { e.preventDefault(); ctx.onToggleTopmost(); }
  else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && !inEditor && ctx.notes.length > 0) {
    e.preventDefault();
    const curIdx = ctx.notes.findIndex((n) => n.file_name === ctx.selectedFile);
    const delta = e.key === 'ArrowDown' ? 1 : -1;
    ctx.onSelect(ctx.notes[curIdx < 0 ? 0 : (curIdx + delta + ctx.notes.length) % ctx.notes.length].file_name);
  } else if (e.key === 'Escape' && !e.defaultPrevented) {
    ctx.onClose();
  }
}
