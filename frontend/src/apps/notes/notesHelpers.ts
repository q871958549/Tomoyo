import { postHost } from '../../lib/ipc';
import type { ContextMenuItem } from '../../lib/types';
import {
  isTextEntryTarget, shouldFocusSearchShortcut, wbPick, type WorkbenchLang,
} from '../clipboard/workbenchUx';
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

export function relTime(ts: number, lang: WorkbenchLang = 'zh'): string {
  if (!ts) return '-';
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (diff < 60) return wbPick(lang, '刚刚', 'now');
  if (diff < 3600) return wbPick(lang, `${Math.floor(diff / 60)}分前`, `${Math.floor(diff / 60)}m`);
  if (diff < 86400) return wbPick(lang, `${Math.floor(diff / 3600)}小时前`, `${Math.floor(diff / 3600)}h`);
  const d = new Date(ts * 1000);
  return `${d.getMonth() + 1}-${d.getDate()}`;
}

export function buildNoteContextMenu(
  item: NoteItem | null,
  deleteArmedFile: string,
  lang: WorkbenchLang = 'zh',
): ContextMenuItem[] {
  if (!item) return [];
  return [
    { id: 'paste', label: wbPick(lang, '复制并贴回原窗口', 'Paste back to previous window') },
    { id: 'copy', label: wbPick(lang, '仅复制 Markdown', 'Copy Markdown') },
    { id: 'pin', label: item.pinned ? wbPick(lang, '取消置顶', 'Unpin note') : wbPick(lang, '置顶备忘', 'Pin note'), checked: item.pinned, disabled: item.archived },
    { id: 'open', label: wbPick(lang, '用系统默认程序打开', 'Open in external app') },
    { id: 'archive', label: item.archived ? wbPick(lang, '从归档恢复', 'Restore from archive') : wbPick(lang, '移入归档箱', 'Archive note') },
    { id: 'sep', label: '', separator: true },
    { id: 'delete', label: deleteArmedFile === item.file_name ? wbPick(lang, '再次点击确认删除', 'Click again to confirm') : wbPick(lang, '永久删除', 'Delete permanently'), danger: true },
  ];
}

export function dispatchNoteCtxAction(
  id: string,
  it: NoteItem | null,
  acts: {
    lang?: WorkbenchLang;
    onToast: (m: string) => void;
    onTogglePin: (file: string) => void;
    onArchiveOrRestore: (it: NoteItem) => void;
    onDelete: (it: NoteItem) => void;
  },
) {
  if (!it) return;
  const L = acts.lang ?? 'zh';
  if (id === 'paste') postHost({ cmd: 'copy_and_paste', text: it.body });
  else if (id === 'copy') { postHost({ cmd: 'copy_text', text: it.body }); acts.onToast(wbPick(L, '✓ 已复制 Markdown', '✓ Copied Markdown')); }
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
    onPasteBack?: () => void;
    onDelete?: () => void;
    onToggleTopmost: () => void;
    onSelect: (file: string) => void;
    onUnpeel?: () => boolean;
    onClose: () => void;
  },
) {
  const inEditor = isTextEntryTarget(e.target);
  const mod = e.ctrlKey || e.metaKey;
  if (shouldFocusSearchShortcut(e)) { e.preventDefault(); ctx.focusSearch(); }
  else if (mod && e.key.toLowerCase() === 'n') { e.preventDefault(); ctx.onCreate(); }
  else if (mod && e.key.toLowerCase() === 's') { e.preventDefault(); ctx.onSave(); }
  else if (mod && e.key === 'Enter' && ctx.onPasteBack) { e.preventDefault(); ctx.onPasteBack(); }
  else if (mod && e.shiftKey && e.key.toLowerCase() === 't') { e.preventDefault(); ctx.onToggleTopmost(); }
  else if (e.key === 'Delete' && !inEditor && ctx.onDelete) { e.preventDefault(); ctx.onDelete(); }
  else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && !inEditor && ctx.notes.length > 0) {
    e.preventDefault();
    const curIdx = ctx.notes.findIndex((n) => n.file_name === ctx.selectedFile);
    const delta = e.key === 'ArrowDown' ? 1 : -1;
    ctx.onSelect(ctx.notes[curIdx < 0 ? 0 : (curIdx + delta + ctx.notes.length) % ctx.notes.length].file_name);
  } else if (e.key === 'Escape' && !e.defaultPrevented) {
    if (ctx.onUnpeel?.()) return;
    ctx.onClose();
  }
}
