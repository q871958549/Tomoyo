export type WorkbenchLang = 'zh' | 'en';
export type WorkbenchId = 'clipboard' | 'translator' | 'notes' | 'ocr' | 'merge';

export interface ShortcutHint {
  id: string;
  keys: string;
  label: string;
}

export function wbPick(lang: WorkbenchLang, zh: string, en: string): string {
  return lang === 'en' ? en : zh;
}

export function resolveWorkbenchLang(...candidates: Array<string | undefined | null>): WorkbenchLang {
  for (const raw of candidates) {
    if (!raw) continue;
    const low = raw.trim().toLowerCase();
    if (low === 'en' || low.startsWith('en-')) return 'en';
    if (low === 'zh' || low.startsWith('zh-')) return 'zh';
  }
  const winTomoyo = typeof window !== 'undefined'
    ? (window.tomoyo as { language?: string; lang?: string } | undefined)
    : undefined;
  const fallback = winTomoyo?.language || winTomoyo?.lang || (typeof document !== 'undefined' ? document.documentElement?.lang : '');
  if (fallback) {
    const low = fallback.trim().toLowerCase();
    if (low === 'en' || low.startsWith('en-')) return 'en';
  }
  return 'zh';
}

export function isTextEntryTarget(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el || typeof el.tagName !== 'string') return false;
  const tag = el.tagName.toUpperCase();
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  const ce = el.getAttribute?.('contenteditable');
  return Boolean(el.isContentEditable || ce === '' || ce === 'true');
}

export function shouldFocusSearchShortcut(
  e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey' | 'target'>,
): boolean {
  if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'f') {
    return true;
  }
  return e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey && !isTextEntryTarget(e.target);
}

export function buildClipboardShortcuts(state: {
  lang?: WorkbenchLang;
  hasCurrent: boolean;
  hasFilters: boolean;
  importOpen?: boolean;
  manageOpen?: boolean;
  deleteArmed?: boolean;
}): ShortcutHint[] {
  const L = state.lang ?? 'zh';
  if (state.importOpen) {
    return [
      { id: 'paste', keys: 'Ctrl+V', label: wbPick(L, '粘贴备份', 'Paste JSON') },
      { id: 'esc', keys: 'Esc', label: wbPick(L, '关闭导入', 'Close import') },
    ];
  }
  if (!state.hasCurrent) {
    const escLbl = state.manageOpen
      ? wbPick(L, '收起菜单', 'Close menu')
      : state.hasFilters
        ? wbPick(L, '清空筛选', 'Clear filter')
        : wbPick(L, '关闭', 'Close');
    return [
      { id: 'search', keys: '/ · Ctrl+F', label: wbPick(L, '搜索', 'Search') },
      { id: 'esc', keys: 'Esc', label: escLbl },
    ];
  }
  const escLbl = state.manageOpen
    ? wbPick(L, '收起菜单', 'Close menu')
    : state.deleteArmed
      ? wbPick(L, '取消确认', 'Cancel')
      : state.hasFilters
        ? wbPick(L, '清空筛选', 'Clear filter')
        : wbPick(L, '关闭', 'Close');
  return [
    { id: 'paste', keys: 'Ctrl+Enter', label: wbPick(L, '贴回 · ↵ 复制', 'Paste · ↵ Copy') },
    { id: 'search', keys: '/ · Ctrl+F', label: wbPick(L, '搜索', 'Search') },
    { id: 'delete', keys: 'Del', label: state.deleteArmed ? wbPick(L, '确认删除', 'Confirm') : wbPick(L, '删除', 'Delete') },
    { id: 'esc', keys: 'Esc', label: escLbl },
  ];
}

export function buildTranslatorShortcuts(state: {
  lang?: WorkbenchLang;
  hasSource: boolean;
  hasResult: boolean;
  drawerOpen?: boolean;
  drawerFilterActive?: boolean;
  optionsOpen?: boolean;
}): ShortcutHint[] {
  const L = state.lang ?? 'zh';
  const escLbl = state.drawerOpen
    ? (state.drawerFilterActive ? wbPick(L, '清空筛选', 'Clear filter') : wbPick(L, '收起侧栏', 'Close drawer'))
    : state.optionsOpen
      ? wbPick(L, '收起选项', 'Close options')
      : wbPick(L, '关闭', 'Close');
  if (!state.hasSource && !state.hasResult) {
    return [
      state.drawerOpen
        ? { id: 'load', keys: '↵', label: wbPick(L, '载入词条', 'Load entry') }
        : { id: 'paste', keys: 'Ctrl+V', label: wbPick(L, '粘贴原文', 'Paste text') },
      { id: 'pin', keys: 'Ctrl+Shift+T', label: wbPick(L, '置顶', 'Pin') },
      { id: 'esc', keys: 'Esc', label: escLbl },
    ];
  }
  if (!state.hasResult) {
    return [
      { id: 'translate', keys: 'Ctrl+Enter', label: wbPick(L, '立即翻译', 'Translate') },
      { id: 'pin', keys: 'Ctrl+Shift+T', label: wbPick(L, '置顶', 'Pin') },
      { id: 'esc', keys: 'Esc', label: escLbl },
    ];
  }
  return [
    { id: 'translate', keys: 'Ctrl+Enter', label: wbPick(L, '重译', 'Retranslate') },
    { id: 'copy', keys: 'Ctrl+Shift+C', label: wbPick(L, '复制译文', 'Copy result') },
    { id: 'pin', keys: 'Ctrl+Shift+T', label: wbPick(L, '置顶', 'Pin') },
    { id: 'esc', keys: 'Esc', label: escLbl },
  ];
}

export function buildNotesShortcuts(state: {
  lang?: WorkbenchLang;
  hasNote: boolean;
  dirty?: boolean;
  archived?: boolean;
  hasFilter?: boolean;
  moreOpen?: boolean;
  inEditor?: boolean;
}): ShortcutHint[] {
  const L = state.lang ?? 'zh';
  const escLbl = state.moreOpen
    ? wbPick(L, '收起工具', 'Close tools')
    : state.hasFilter
      ? wbPick(L, '清空筛选', 'Clear filter')
      : state.hasNote && state.dirty && !state.archived
        ? wbPick(L, '保存并关闭', 'Save & close')
        : wbPick(L, '关闭', 'Close');
  if (!state.hasNote) {
    return [
      { id: 'new', keys: 'Ctrl+N', label: wbPick(L, '新建备忘', 'New note') },
      { id: 'search', keys: '/ · Ctrl+F', label: wbPick(L, '搜索', 'Search') },
      { id: 'esc', keys: 'Esc', label: escLbl },
    ];
  }
  if (state.inEditor) {
    return [
      { id: 'paste', keys: 'Ctrl+Enter', label: wbPick(L, '贴回原窗', 'Paste back') },
      { id: 'save', keys: 'Ctrl+S', label: wbPick(L, '保存', 'Save') },
      { id: 'search', keys: '/ · Ctrl+F', label: wbPick(L, '搜索', 'Search') },
      { id: 'esc', keys: 'Esc', label: escLbl },
    ];
  }
  const primary: ShortcutHint = state.dirty && !state.archived
    ? { id: 'save', keys: 'Ctrl+S', label: wbPick(L, '立即保存', 'Save') }
    : { id: 'paste', keys: 'Ctrl+Enter', label: wbPick(L, '贴回原窗', 'Paste back') };
  return [
    primary,
    { id: 'search', keys: '/ · Ctrl+F', label: wbPick(L, '搜索', 'Search') },
    { id: 'delete', keys: 'Del', label: wbPick(L, '删除', 'Delete') },
    { id: 'esc', keys: 'Esc', label: escLbl },
  ];
}

export function buildOcrShortcuts(state: {
  lang?: WorkbenchLang;
  hasText: boolean;
  hasBoxes?: boolean;
  hasOverlay?: boolean;
}): ShortcutHint[] {
  const L = state.lang ?? 'zh';
  const escLbl = state.hasOverlay ? wbPick(L, '还原视图', 'Reset view') : wbPick(L, '关闭', 'Close');
  if (!state.hasText) {
    return [
      { id: 'pin', keys: 'Ctrl+Shift+T', label: wbPick(L, '置顶', 'Pin') },
      { id: 'esc', keys: 'Esc', label: escLbl },
    ];
  }
  const out: ShortcutHint[] = [
    { id: 'copy', keys: 'Ctrl+Shift+C', label: wbPick(L, '复制全文', 'Copy all') },
  ];
  if (state.hasBoxes) {
    out.push({ id: 'box', keys: wbPick(L, '双击框', 'Dbl-click'), label: wbPick(L, '复制区块', 'Copy box') });
  }
  out.push(
    { id: 'pin', keys: 'Ctrl+Shift+T', label: wbPick(L, '置顶', 'Pin') },
    { id: 'esc', keys: 'Esc', label: escLbl },
  );
  return out;
}

export function buildMergeShortcuts(state: {
  lang?: WorkbenchLang;
  itemCount: number;
  hasOverlay?: boolean;
}): ShortcutHint[] {
  const L = state.lang ?? 'zh';
  const escLbl = state.hasOverlay ? wbPick(L, '还原视图', 'Reset view') : wbPick(L, '关闭', 'Close');
  if (state.itemCount < 2) {
    return [
      { id: 'paste', keys: 'Ctrl+V', label: wbPick(L, '粘贴图片', 'Paste images') },
      { id: 'esc', keys: 'Esc', label: escLbl },
    ];
  }
  return [
    { id: 'export', keys: 'Ctrl+Enter', label: wbPick(L, '复制并保存', 'Copy & save') },
    { id: 'copy', keys: 'Ctrl+C', label: wbPick(L, '仅复制', 'Copy image') },
    { id: 'paste', keys: 'Ctrl+V', label: wbPick(L, '追加图片', 'Add image') },
    { id: 'esc', keys: 'Esc', label: escLbl },
  ];
}
