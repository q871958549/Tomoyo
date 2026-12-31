<script lang="ts">
  import { onMount } from 'svelte';
  import { CalendarDays, Pin, Plus, Settings, X } from '@lucide/svelte';
  import { applyThemeClass, installErrorTelemetry, postHost } from '../../lib/ipc';
  import type { ContextMenuItem } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import ContextMenu from '../../lib/ui/ContextMenu.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import WorkbenchFooter from '../clipboard/WorkbenchFooter.svelte';
  import {
    buildNotesShortcuts, resolveWorkbenchLang, wbPick, type WorkbenchLang,
  } from '../clipboard/workbenchUx';
  import NotesEditor from './NotesEditor.svelte';
  import NotesList from './NotesList.svelte';
  import NotesSidebar from './NotesSidebar.svelte';
  import {
    buildNoteContextMenu, buildSaveSnapshot, dispatchNoteCtxAction, findNoteByTarget,
    handleNotesKeydown, relTime, type SaveSnapshot,
  } from './notesHelpers';
  import type { EditorViewMode, NoteFilter, NoteItem, NoteMutateRes, NotesListRes, TagCount } from './types';

  let { lang: propLang }: { lang?: WorkbenchLang } = $props();
  let lang = $derived(resolveWorkbenchLang(propLang));

  let notes = $state<NoteItem[]>([]);
  let tags = $state<TagCount[]>([]);
  let notesDir = $state('');
  let total = $state(0);
  let pinnedCount = $state(0);
  let todoNotesCount = $state(0);
  let archivedCount = $state(0);
  let activeFilter = $state<NoteFilter>('all');
  let activeTag = $state('');
  let query = $state('');
  let selectedFile = $state('');
  let titleDraft = $state('');
  let bodyDraft = $state('');
  let tagsDraft = $state<string[]>([]);
  let dirty = $state(false);
  let saving = $state(false);
  let deleteArmedFile = $state('');
  let moreToolsOpen = $state(false);
  let viewMode = $state<EditorViewMode>('split');
  let topmostActive = $state(false);
  let closing = false;
  let inEditor = $state(false);
  let toast = $state('');
  let searchEl: HTMLInputElement | undefined = $state();
  let ctx = $state<{ open: boolean; x: number; y: number; item: NoteItem | null }>({ open: false, x: 0, y: 0, item: null });

  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let autoSaveTimer: ReturnType<typeof setTimeout> | null = null;

  let current = $derived(notes.find((n) => n.file_name === selectedFile) ?? null);
  let hasFilter = $derived(Boolean(query.trim() || activeTag || activeFilter !== 'all'));
  let effectiveToast = $derived(
    toast || wbPick(lang, '自动保存到本地纯文本，随时记录或贴回', 'Auto-saved locally as plain text — ready to write or paste back'),
  );
  let footerHints = $derived(
    buildNotesShortcuts({
      lang,
      hasNote: current !== null,
      dirty,
      archived: Boolean(current?.archived),
      hasFilter,
      moreOpen: moreToolsOpen,
      inEditor,
    }),
  );

  function syncDraftFrom(item: NoteItem | null) {
    titleDraft = item?.title ?? '';
    bodyDraft = item?.body ?? '';
    tagsDraft = item ? [...item.tags] : [];
    dirty = false;
  }

  function snapshotCurrent(): SaveSnapshot | null {
    return buildSaveSnapshot(current, titleDraft, bodyDraft, tagsDraft);
  }

  function selectNote(fileName: string) {
    if (fileName === selectedFile) return;
    if (dirty) {
      const snap = snapshotCurrent();
      if (snap) void flushSave(snap);
    }
    deleteArmedFile = '';
    selectedFile = fileName;
    syncDraftFrom(notes.find((n) => n.file_name === fileName) ?? null);
  }

  async function reloadList(focusFile?: string) {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const res = await window.tomoyo.callPlugin<NotesListRes>('list', {
        query: query.trim(), filter: activeFilter, tag: activeTag, focus_file: focusFile ?? '',
      });
      notes = Array.isArray(res?.notes) ? res.notes : [];
      tags = Array.isArray(res?.tags) ? res.tags : [];
      notesDir = res?.notes_dir || notesDir;
      total = res?.total ?? notes.length;
      pinnedCount = res?.pinned_count ?? 0;
      todoNotesCount = res?.todo_notes_count ?? 0;
      archivedCount = res?.archived_count ?? 0;
      const wanted = focusFile || selectedFile;
      selectedFile = wanted && notes.some((n) => n.file_name === wanted) ? wanted : (notes[0]?.file_name || '');
      if (!dirty) syncDraftFrom(notes.find((n) => n.file_name === selectedFile) ?? null);
    } catch (err) {
      toast = `✗ ${wbPick(lang, '加载备忘录失败：', 'Load failed: ')}${String(err)}`;
    }
  }

  function onSearchInput() {
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => { void reloadList(); }, 120);
  }

  function scheduleSave() {
    dirty = true;
    if (autoSaveTimer) clearTimeout(autoSaveTimer);
    autoSaveTimer = setTimeout(() => { void flushSave(); }, 600);
  }

  async function flushSave(explicit?: SaveSnapshot) {
    if (autoSaveTimer) { clearTimeout(autoSaveTimer); autoSaveTimer = null; }
    const snap = explicit ?? snapshotCurrent();
    if (!window.tomoyo?.callPlugin || !snap) return;
    saving = true;
    try {
      const res = await window.tomoyo.callPlugin<NoteMutateRes>('save', { ...snap });
      if (selectedFile === snap.file_name && bodyDraft === snap.body && (titleDraft.trim() || '未命名备忘') === snap.title) {
        dirty = false;
      }
      if (res?.note) notes = notes.map((n) => (n.file_name === res.note!.file_name ? res.note! : n));
      toast = wbPick(lang, '✓ 已保存到本地 Markdown', '✓ Saved locally');
      void reloadList(selectedFile || snap.file_name);
    } catch (err) {
      toast = `✗ ${wbPick(lang, '保存失败：', 'Save failed: ')}${String(err)}`;
    } finally {
      saving = false;
    }
  }

  async function createNote(opts: { title?: string; body?: string; daily?: boolean } = {}) {
    if (!window.tomoyo?.callPlugin) return;
    if (dirty) await flushSave();
    try {
      const res = await window.tomoyo.callPlugin<NoteMutateRes>('create', opts);
      activeFilter = 'all'; activeTag = ''; query = '';
      if (res?.note) {
        selectedFile = res.note.file_name;
        await reloadList(res.note.file_name);
        syncDraftFrom(res.note);
        toast = opts.daily ? wbPick(lang, '✓ 已打开今日速记', "✓ Opened today's note") : wbPick(lang, '✓ 已新建本地备忘录', '✓ Created new note');
      }
    } catch (err) {
      toast = `✗ ${wbPick(lang, '新建失败：', 'Create failed: ')}${String(err)}`;
    }
  }

  async function togglePin(fileName: string) {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const res = await window.tomoyo.callPlugin<NoteMutateRes>('toggle_pin', { file_name: fileName });
      toast = res?.pinned ? wbPick(lang, '★ 已置顶收藏', '★ Pinned note') : wbPick(lang, '已取消置顶', 'Unpinned note');
      await reloadList(fileName);
    } catch (err) {
      toast = `✗ ${wbPick(lang, '置顶操作失败：', 'Pin failed: ')}${String(err)}`;
    }
  }

  async function toggleTodo(lineIdx: number) {
    if (!window.tomoyo?.callPlugin || !current || current.archived) return;
    if (dirty) await flushSave();
    try {
      const res = await window.tomoyo.callPlugin<NoteMutateRes>('toggle_todo', { file_name: current.file_name, line_idx: lineIdx });
      if (res?.note) syncDraftFrom(res.note);
      await reloadList(current.file_name);
    } catch (err) {
      toast = `✗ ${wbPick(lang, '切换待办失败：', 'Toggle failed: ')}${String(err)}`;
    }
  }

  async function archiveOrRestore(item: NoteItem) {
    if (!window.tomoyo?.callPlugin) return;
    try {
      await window.tomoyo.callPlugin(item.archived ? 'restore' : 'archive', { file_name: item.file_name });
      dirty = false;
      toast = item.archived ? wbPick(lang, '✓ 已从归档恢复', '✓ Restored note') : wbPick(lang, '✓ 已移入归档箱', '✓ Archived note');
      await reloadList();
    } catch (err) {
      toast = `✗ ${wbPick(lang, '操作失败：', 'Action failed: ')}${String(err)}`;
    }
  }

  async function deleteNote(item: NoteItem) {
    if (!window.tomoyo?.callPlugin) return;
    if (deleteArmedFile !== item.file_name) {
      deleteArmedFile = item.file_name;
      toast = wbPick(lang, '再次点击或按 Del 确认删除', 'Press Del or click again to confirm delete');
      setTimeout(() => { if (deleteArmedFile === item.file_name) deleteArmedFile = ''; }, 3500);
      return;
    }
    deleteArmedFile = '';
    try {
      await window.tomoyo.callPlugin('delete', { file_name: item.file_name, archived: item.archived });
      dirty = false;
      toast = wbPick(lang, '✓ 已永久删除本地备忘文件', '✓ Deleted note');
      await reloadList();
    } catch (err) {
      toast = `✗ ${wbPick(lang, '删除失败：', 'Delete failed: ')}${String(err)}`;
    }
  }

  async function requestClose() {
    if (closing) return;
    closing = true;
    if (dirty && current && !current.archived) await flushSave();
    postHost({ cmd: 'close' });
  }

  async function openWikiLink(target: string) {
    const clean = target.trim();
    if (!clean) return;
    const allHit = findNoteByTarget(notes, clean);
    if (allHit) { selectNote(allHit.file_name); return; }
    if (hasFilter) {
      activeFilter = 'all'; activeTag = ''; query = '';
      await reloadList();
      const refreshedHit = findNoteByTarget(notes, clean);
      if (refreshedHit) { selectNote(refreshedHit.file_name); return; }
    }
    await createNote({ title: clean, body: '' });
  }

  async function exportAll() {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const res = await window.tomoyo.callPlugin<NoteMutateRes>('export_all', {});
      postHost({ cmd: 'copy_text', text: String(res?.json || '[]') });
      toast = wbPick(lang, '✓ 全部活跃备忘 JSON 备份已复制到剪贴板', '✓ Exported notes JSON to clipboard');
    } catch (err) {
      toast = `✗ ${wbPick(lang, '导出失败：', 'Export failed: ')}${String(err)}`;
    }
  }

  let ctxItems = $derived.by<ContextMenuItem[]>(() => buildNoteContextMenu(ctx.item, deleteArmedFile, lang));

  onMount(() => {
    installErrorTelemetry('notes_workbench');
    applyThemeClass(window.tomoyo?.theme || 'dark');
    void reloadList(window.tomoyo?.initialQuery || '');
    window.tomoyo?.onEnter?.((action) => { if (action?.initial) return; void reloadList(action?.payload || ''); });

    const onKey = (e: KeyboardEvent) => handleNotesKeydown(e, {
      notes,
      selectedFile,
      focusSearch: () => { searchEl?.focus(); searchEl?.select(); },
      onCreate: () => { void createNote({}); },
      onSave: () => { void flushSave(); },
      onPasteBack: current ? () => { postHost({ cmd: 'copy_and_paste', text: bodyDraft }); toast = wbPick(lang, '✓ 已贴回原窗口', '✓ Pasted back'); } : undefined,
      onDelete: current ? () => { void deleteNote(current); } : undefined,
      onToggleTopmost: () => { topmostActive = !topmostActive; postHost({ cmd: 'toggle_pin_topmost' }); },
      onSelect: selectNote,
      onUnpeel: () => {
        if (ctx.open) { ctx.open = false; return true; }
        if (moreToolsOpen) { moreToolsOpen = false; return true; }
        if (deleteArmedFile) { deleteArmedFile = ''; return true; }
        if (hasFilter) { activeFilter = 'all'; activeTag = ''; query = ''; searchEl?.blur(); void reloadList(); return true; }
        if (document.activeElement === searchEl) { searchEl?.blur(); return false; }
        return false;
      },
      onClose: () => { void requestClose(); },
    });
    window.addEventListener('keydown', onKey);
    return () => { window.removeEventListener('keydown', onKey); };
  });
</script>

<div
  class="wb-shell"
  role="presentation"
  onfocusin={(e) => { const t = e.target as HTMLElement | null; inEditor = Boolean(t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable)); }}
  onfocusout={() => { queueMicrotask(() => { const a = document.activeElement as HTMLElement | null; inEditor = Boolean(a && (a.tagName === 'INPUT' || a.tagName === 'TEXTAREA' || a.isContentEditable)); }); }}
>
  <header class="wb-head">
    <div class="na-hl">
      <strong>{wbPick(lang, '本地备忘录工作台', 'Notes Workbench')}</strong>
      <span class="t-pill">{total} {wbPick(lang, '条笔记', 'notes')}</span>
      {#if todoNotesCount > 0}<span class="t-pill" style="color:var(--warn)">{todoNotesCount} {wbPick(lang, '待办', 'to-dos')}</span>{/if}
    </div>
    <div class="na-hr">
      <div style="width:240px">
        <Input type="search" size="sm" bind:inputEl={searchEl} bind:value={query} placeholder={wbPick(lang, '搜索标题、正文、#标签… (/ 或 Ctrl+F)', 'Search notes or #tags… (/ or Ctrl+F)')} oninput={onSearchInput} />
      </div>
      <Button variant="primary" size="sm" onclick={() => void createNote({})}><Plus size={13.5} />{wbPick(lang, '新建', 'New')}</Button>
      <Button variant="secondary" size="sm" onclick={() => void createNote({ daily: true })}><CalendarDays size={13.5} />{wbPick(lang, '今日速记', 'Today')}</Button>
      <Button variant="icon" size="sm" active={topmostActive} title={wbPick(lang, '便签置顶 (Ctrl+Shift+T)', 'Pin on top (Ctrl+Shift+T)')} onclick={() => { topmostActive = !topmostActive; postHost({ cmd: 'toggle_pin_topmost' }); }}><Pin size={14} /></Button>
      <Button variant="icon" size="sm" title={wbPick(lang, '备忘录插件设置', 'Notes settings')} onclick={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.notes' })}><Settings size={14} /></Button>
      <Button variant="icon" size="sm" title={wbPick(lang, '关闭窗口', 'Close')} onclick={() => void requestClose()}><X size={14} /></Button>
    </div>
  </header>

  <div class="na-main">
    <NotesSidebar
      {activeFilter} {activeTag} {total} {pinnedCount} {todoNotesCount} {archivedCount} {tags}
      onSelectFilter={(f) => { activeFilter = f; void reloadList(); }}
      onSelectTag={(t) => { activeTag = t; void reloadList(); }}
      onCreateNote={() => void createNote({})}
      onOpenDaily={() => void createNote({ daily: true })}
      onOpenDir={() => notesDir && postHost({ cmd: 'open_path', path: notesDir })}
      onExportAll={() => void exportAll()}
      onOpenSettings={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.notes' })}
    />

    <NotesList
      {lang} {hasFilter} {notes} {selectedFile} {relTime}
      onSelectNote={selectNote}
      onContextMenu={(e, item) => { selectNote(item.file_name); ctx = { open: true, x: e.clientX, y: e.clientY, item }; }}
    />

    <NotesEditor
      {lang} note={current} {titleDraft} {bodyDraft} {tagsDraft} {dirty} {saving}
      deleteArmed={Boolean(current && deleteArmedFile === current.file_name)}
      moreOpen={moreToolsOpen} {viewMode} {topmostActive}
      onChangeTitle={(v) => { titleDraft = v; scheduleSave(); }}
      onChangeBody={(v) => { bodyDraft = v; scheduleSave(); }}
      onChangeTags={(t) => { tagsDraft = t; scheduleSave(); }}
      onChangeView={(m) => (viewMode = m)}
      onToggleMore={() => (moreToolsOpen = !moreToolsOpen)}
      onSaveNow={() => void flushSave()}
      onTogglePin={() => current && void togglePin(current.file_name)}
      onToggleTodo={(lineIdx) => void toggleTodo(lineIdx)}
      onArchiveOrRestore={() => current && void archiveOrRestore(current)}
      onDelete={() => current && void deleteNote(current)}
      onOpenWikiLink={(target) => void openWikiLink(target)}
      onSelectTag={(t) => { activeTag = t; void reloadList(); }}
      onCreateFirst={() => void createNote({})}
      onOpenDaily={() => void createNote({ daily: true })}
      onToggleTopmost={() => { topmostActive = !topmostActive; postHost({ cmd: 'toggle_pin_topmost' }); }}
      onToast={(m) => (toast = m)}
    />
  </div>

  <WorkbenchFooter workbench="notes" toast={effectiveToast} hints={footerHints} />
</div>

<ContextMenu
  open={ctx.open} x={ctx.x} y={ctx.y} items={ctxItems}
  onselect={(id) => dispatchNoteCtxAction(id, ctx.item, {
    lang,
    onToast: (m) => (toast = m),
    onTogglePin: (f) => { void togglePin(f); },
    onArchiveOrRestore: (it) => { void archiveOrRestore(it); },
    onDelete: (it) => { void deleteNote(it); },
  })}
  onclose={() => (ctx.open = false)}
/>

<style>
  .na-hl, .na-hr { display: flex; align-items: center; gap: 7px; flex-wrap: wrap; }
  .na-main { flex: 1; display: flex; min-height: 0; overflow: hidden; }
</style>
