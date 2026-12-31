import { isTextEntryTarget } from '../clipboard/workbenchUx';
import type { HistItem, WordItem } from './TranslatorDrawer.svelte';

export interface TranslatorKeyCtx {
  primaryTranslation: string;
  drawerOpen: boolean;
  drawerQuery: string;
  drawerCount: number;
  drawerIdx: number;
  optionsOpen: boolean;
  ctxOpen: boolean;
  onTranslate: (thenCopy: boolean) => void;
  onCopyResult: () => void;
  onTogglePin: () => void;
  onMoveDrawerIdx: (idx: number) => void;
  onLoadDrawerIdx: (idx: number) => void;
  onCloseCtx: () => void;
  onClearDrawerQuery: () => void;
  onCloseDrawer: () => void;
  onCloseOptions: () => void;
  onClose: () => void;
}

export function handleTranslatorKeydown(e: KeyboardEvent, ctx: TranslatorKeyCtx): void {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key === 'Enter') {
    e.preventDefault();
    ctx.onTranslate(e.shiftKey);
  } else if (mod && e.shiftKey && e.key.toLowerCase() === 'c' && ctx.primaryTranslation) {
    e.preventDefault();
    ctx.onCopyResult();
  } else if (
    mod && !e.shiftKey && e.key.toLowerCase() === 'c'
    && !isTextEntryTarget(e.target) && !window.getSelection()?.toString() && ctx.primaryTranslation
  ) {
    e.preventDefault();
    ctx.onCopyResult();
  } else if (mod && e.shiftKey && e.key.toLowerCase() === 't') {
    e.preventDefault();
    ctx.onTogglePin();
  } else if (ctx.drawerOpen && ctx.drawerCount > 0 && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
    e.preventDefault();
    const delta = e.key === 'ArrowDown' ? 1 : -1;
    const next = (ctx.drawerIdx + delta + ctx.drawerCount) % ctx.drawerCount;
    ctx.onMoveDrawerIdx(next);
  } else if (ctx.drawerOpen && ctx.drawerCount > 0 && e.key === 'Enter' && !mod && !e.shiftKey && !e.defaultPrevented) {
    const tgt = e.target as HTMLElement | null;
    if (tgt?.tagName !== 'TEXTAREA' && tgt?.tagName !== 'BUTTON') {
      e.preventDefault();
      ctx.onLoadDrawerIdx(ctx.drawerIdx);
    }
  } else if (e.key === 'Escape' && !e.defaultPrevented) {
    if (ctx.ctxOpen) ctx.onCloseCtx();
    else if (ctx.drawerOpen && ctx.drawerQuery.trim()) ctx.onClearDrawerQuery();
    else if (ctx.drawerOpen) ctx.onCloseDrawer();
    else if (ctx.optionsOpen) ctx.onCloseOptions();
    else ctx.onClose();
  }
}

export function extractGlobalPasteText(e: ClipboardEvent): string | null {
  if (isTextEntryTarget(e.target)) return null;
  const txt = e.clipboardData?.getData('text/plain')?.trim() || '';
  return txt || null;
}

export function filterTranslatorDrawer(
  mode: 'wordbook' | 'history' | null,
  wordbook: WordItem[],
  history: HistItem[],
  query: string,
): Array<{ text: string; target: string }> {
  const q = query.trim().toLowerCase();
  if (mode === 'wordbook') {
    return wordbook
      .filter((w) => !q || w.word.toLowerCase().includes(q) || w.translation.toLowerCase().includes(q))
      .map((w) => ({ text: w.word, target: 'auto' }));
  }
  if (mode === 'history') {
    return history
      .filter((h) => !q || h.source.toLowerCase().includes(q) || h.translated.toLowerCase().includes(q))
      .map((h) => ({ text: h.source, target: h.target_lang || 'auto' }));
  }
  return [];
}
