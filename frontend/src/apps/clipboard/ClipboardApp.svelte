<script lang="ts">
  import { onMount } from 'svelte';
  import { applyThemeClass, installErrorTelemetry, postHost } from '../../lib/ipc';
  import ContextMenu from '../../lib/ui/ContextMenu.svelte';
  import ClipboardDetail from './ClipboardDetail.svelte';
  import ClipboardHeader from './ClipboardHeader.svelte';
  import ClipboardListPane from './ClipboardListPane.svelte';
  import ClipboardSidebar from './ClipboardSidebar.svelte';
  import WorkbenchFooter from './WorkbenchFooter.svelte';
  import {
    buildClipContextMenu, composeClipFilterQuery, EMPTY_COUNTS, fmtClipTime,
    type AppCount, type ClipBoot, type ClipCounts, type ClipItem, type ClipMutateRes, type TagCount,
  } from './clipTypes';
  import {
    buildClipboardShortcuts, isTextEntryTarget, resolveWorkbenchLang, shouldFocusSearchShortcut, wbPick, type WorkbenchLang,
  } from './workbenchUx';

  let { lang: propLang }: { lang?: WorkbenchLang } = $props();
  const initialBoot = (window.__TOMOYO_CLIP_INIT__ ?? {}) as ClipBoot;

  let lang = $derived(resolveWorkbenchLang(propLang, initialBoot.language, initialBoot.lang));
  let items = $state<ClipItem[]>(initialBoot.items || []);
  let tags = $state<TagCount[]>(initialBoot.tags || []);
  let apps = $state<AppCount[]>(initialBoot.apps || []);
  let counts = $state<ClipCounts>(initialBoot.counts ?? EMPTY_COUNTS);
  let total = $state(initialBoot.total ?? (initialBoot.items?.length || 0));
  let captureEnabled = $state(initialBoot.capture_enabled !== false);
  let typeFilter = $state(''), pinnedOnly = $state(false), timeFilter = $state('');
  let appFilter = $state(''), tagFilter = $state(''), query = $state('');
  let selectedKey = $state(initialBoot.focus_key || initialBoot.items?.[0]?.key || '');
  let draftText = $state(''), draftTag = $state(''), draftNote = $state('');
  let clearArmed = $state(false), deleteArmedKey = $state('');
  let topmostActive = $state(false), manageOpen = $state(false), importOpen = $state(false);
  let importJson = $state(''), toast = $state('');
  let ctx = $state<{ open: boolean; x: number; y: number; item: ClipItem | null }>({ open: false, x: 0, y: 0, item: null });
  let searchEl: HTMLInputElement | undefined = $state();
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let focusTimer: ReturnType<typeof setTimeout> | null = null;
  let previewCache = $state<Record<string, string>>({});

  let current = $derived(items.find((i) => i.key === selectedKey) ?? null);
  let hasFilters = $derived(Boolean(typeFilter || pinnedOnly || timeFilter || appFilter || tagFilter || query.trim()));
  let effectiveToast = $derived(
    toast || (current
      ? wbPick(lang, '按回车或双击即可复制当前条目', 'Press Enter or double-click an item to copy')
      : wbPick(lang, '复制任意文本、图片或文件后自动收录', 'Copied text, images, and files appear here automatically')),
  );
  let footerHints = $derived(
    buildClipboardShortcuts({
      lang, hasCurrent: current !== null, hasFilters, importOpen, manageOpen,
      deleteArmed: Boolean(current && deleteArmedKey === current.key),
    }),
  );
  let ctxItems = $derived(buildClipContextMenu(ctx.item, deleteArmedKey, lang));

  $effect(() => {
    if (current) { draftText = current.text || ''; draftTag = current.tag || ''; draftNote = current.note || ''; }
    const item = current;
    if (item?.kind === 'image' && !item.image_url && !previewCache[item.key] && window.tomoyo?.callPlugin) {
      const key = item.key;
      void window.tomoyo.callPlugin<{ image_url?: string | null }>('get_image', { id_key: key }).then((res) => {
        if (!res?.image_url) return;
        const keys = Object.keys(previewCache);
        const next = { ...previewCache, [key]: res.image_url };
        if (keys.length >= 8) delete next[keys[0]];
        previewCache = next;
      }).catch(() => {});
    }
  });

  async function reloadList(focusKey?: string) {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const d = await window.tomoyo.callPlugin<ClipBoot>('list', {
        query: composeClipFilterQuery({ pinnedOnly, typeFilter, timeFilter, appFilter, tagFilter, query }),
        focus_key: focusKey ?? '',
      });
      items = Array.isArray(d?.items) ? d.items : [];
      tags = Array.isArray(d?.tags) ? d.tags : [];
      apps = Array.isArray(d?.apps) ? d.apps : [];
      if (d?.counts) counts = d.counts;
      total = d?.total ?? items.length;
      captureEnabled = d?.capture_enabled !== false;
      if (focusKey && items.some((i) => i.key === focusKey)) selectedKey = focusKey;
      else if (!items.some((i) => i.key === selectedKey)) selectedKey = items[0]?.key || '';
    } catch (err) {
      toast = `✗ ${wbPick(lang, '加载剪贴板失败：', 'Load failed: ')}${String(err)}`;
    }
  }

  function resetFilters() {
    typeFilter = ''; pinnedOnly = false; timeFilter = ''; appFilter = ''; tagFilter = ''; query = '';
    void reloadList();
  }

  function onSearchInput() {
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => { void reloadList(); }, 130);
  }

  async function runMutation(method: string, params: Record<string, unknown> = {}) {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const msg = await window.tomoyo.callPlugin<ClipMutateRes>(method, params);
      if (typeof msg?.key === 'string' && msg.key) selectedKey = msg.key;
      if (msg?.ok === false) toast = `✗ ${msg.message || wbPick(lang, '操作失败', 'Action failed')}`;
      else if (msg?.action === 'update') toast = wbPick(lang, '✓ 已保存修改并同步剪贴板库', '✓ Saved item changes');
      else if (msg?.action === 'delete') toast = wbPick(lang, '✓ 已删除记录', '✓ Deleted item');
      else if (msg?.action === 'clear') toast = wbPick(lang, `✓ 已清理 ${msg.count || 0} 条非置顶记录`, `✓ Cleared ${msg.count || 0} unpinned items`);
      else if (msg?.action === 'import') toast = wbPick(lang, `✓ 已导入 ${msg.count || 0} 条记录`, `✓ Imported ${msg.count || 0} items`);
      else if (msg?.action === 'pin') toast = msg.pinned ? wbPick(lang, '★ 已置顶收藏', '★ Pinned item') : wbPick(lang, '已取消置顶', 'Unpinned item');
      await reloadList();
    } catch (err) {
      toast = `✗ ${wbPick(lang, '操作失败：', 'Action failed: ')}${String(err)}`;
    }
  }

  function saveDetail() {
    if (!current) return;
    void runMutation('update', {
      id_key: current.key, text: current.kind === 'text' ? draftText : null,
      tag: draftTag.trim(), note: draftNote.trim(),
    });
  }

  async function exportBackup() {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const res = await window.tomoyo.callPlugin<{ json?: string }>('export', {});
      postHost({ cmd: 'copy_text', text: String(res?.json || '[]') });
      toast = wbPick(lang, '✓ JSON 备份已复制到剪贴板', '✓ JSON backup copied to clipboard');
      manageOpen = false;
    } catch (err) {
      toast = `✗ ${wbPick(lang, '导出失败：', 'Export failed: ')}${String(err)}`;
    }
  }

  function copyItem(it: ClipItem | null, singleLine = false) {
    if (!it) return;
    if (it.kind === 'image' && it.image_path) {
      postHost({ cmd: 'copy_image', path: it.image_path });
      toast = wbPick(lang, '✓ 已复制图片到剪贴板', '✓ Copied image to clipboard');
      return;
    }
    if (it.kind === 'files' && !singleLine) {
      const paths = it.files?.length ? it.files : (it.text || '').split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
      if (paths.length) {
        postHost({ cmd: 'copy_files', paths });
        toast = wbPick(lang, `✓ 已复制 ${paths.length} 个文件到剪贴板`, `✓ Copied ${paths.length} files`);
        return;
      }
    }
    let txt = it.key === current?.key ? draftText : (it.text || '');
    if (singleLine) txt = txt.split(/\s+/).filter(Boolean).join(' ');
    postHost({ cmd: 'copy_text', text: txt });
    toast = singleLine ? wbPick(lang, '✓ 已复制单行纯文本', '✓ Copied as single line') : wbPick(lang, '✓ 已复制到剪贴板', '✓ Copied to clipboard');
  }

  function pasteItem(it: ClipItem | null) {
    if (!it) return;
    if (it.kind === 'image' && it.image_path) {
      postHost({ cmd: 'copy_image', path: it.image_path, paste: true });
      toast = wbPick(lang, '✓ 正在贴回图片…', '✓ Pasting image…');
      return;
    }
    if (it.kind === 'files') {
      const paths = it.files?.length ? it.files : (it.text || '').split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
      if (paths.length) {
        postHost({ cmd: 'copy_files', paths, paste: true });
        toast = wbPick(lang, `✓ 正在贴回 ${paths.length} 个文件…`, `✓ Pasting ${paths.length} files…`);
        return;
      }
    }
    const txt = it.key === current?.key ? draftText : (it.text || '');
    postHost({ cmd: 'copy_and_paste', text: txt });
    toast = wbPick(lang, '✓ 已贴回原窗口', '✓ Pasted back');
  }

  function translateItem(it: ClipItem | null) {
    if (!it || it.kind !== 'text') return;
    const txt = (it.key === current?.key ? draftText : (it.text || '')).trim();
    if (!txt) return;
    postHost({ cmd: 'open_plugin_ui', plugin_id: 'dev.tomoyo.translate', query: txt });
    toast = wbPick(lang, `已发送 ${txt.length} 字到 Tomoyo 翻译`, `Sent ${txt.length} chars to Translator`);
  }

  async function pinDesktop(it: ClipItem | null) {
    if (!it || !window.tomoyo?.callPlugin) return;
    const res = await window.tomoyo.callPlugin<{ ok?: boolean; message?: string }>('pin_item', {
      kind: it.kind,
      text: it.key === current?.key ? draftText : (it.text || ''),
      path: it.image_path || it.files?.[0] || '',
    });
    toast = res?.ok === false
      ? (res.message || wbPick(lang, '贴图失败', 'Pin failed'))
      : wbPick(lang, '◈ 已贴到桌面', '◈ Pinned to desktop');
  }

  function clearUnpinned() {
    if (!clearArmed) { clearArmed = true; setTimeout(() => { clearArmed = false; }, 3500); return; }
    clearArmed = false; manageOpen = false;
    void runMutation('clear_unpinned');
  }

  function requestDelete(key: string) {
    if (deleteArmedKey !== key) {
      deleteArmedKey = key;
      toast = wbPick(lang, '再次点击或按 Del 确认删除', 'Press Del or click again to confirm delete');
      setTimeout(() => { if (deleteArmedKey === key) deleteArmedKey = ''; }, 3500);
      return;
    }
    deleteArmedKey = '';
    void runMutation('delete', { id_key: key });
  }

  onMount(() => {
    installErrorTelemetry('clip_workbench');
    applyThemeClass(initialBoot.theme || window.tomoyo?.theme || 'dark');
    if (window.tomoyo?.callPlugin && !initialBoot.items) void reloadList(window.tomoyo.initialQuery || '');
    window.tomoyo?.onEnter?.((action) => { if (action?.initial) return; void reloadList(action?.payload || ''); });

    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inTextarea = target?.tagName === 'TEXTAREA';
      const inOtherInput = target?.tagName === 'INPUT' && target !== searchEl;
      const mod = e.ctrlKey || e.metaKey;
      if (!importOpen && shouldFocusSearchShortcut(e)) {
        e.preventDefault(); searchEl?.focus(); searchEl?.select();
      } else if (mod && e.key === 'Enter' && !importOpen && current) {
        e.preventDefault(); pasteItem(current);
      } else if (mod && e.key.toLowerCase() === 's') {
        e.preventDefault(); saveDetail();
      } else if (mod && !e.shiftKey && e.key.toLowerCase() === 'c' && !isTextEntryTarget(target) && !window.getSelection()?.toString() && !importOpen && current) {
        e.preventDefault(); copyItem(current, false);
      } else if (mod && e.shiftKey && e.key.toLowerCase() === 't') {
        e.preventDefault(); topmostActive = !topmostActive; postHost({ cmd: 'toggle_pin_topmost' });
      } else if (e.key === 'Delete' && !isTextEntryTarget(target) && !importOpen && current) {
        e.preventDefault(); requestDelete(current.key);
      } else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && !inTextarea && !inOtherInput && !importOpen && items.length > 0) {
        e.preventDefault();
        const curIdx = items.findIndex((i) => i.key === selectedKey);
        const delta = e.key === 'ArrowDown' ? 1 : -1;
        selectedKey = items[curIdx < 0 ? 0 : (curIdx + delta + items.length) % items.length].key;
        document.querySelector(`[data-clip-key="${CSS.escape(selectedKey)}"]`)?.scrollIntoView({ block: 'nearest' });
      } else if (e.key === 'Enter' && !e.defaultPrevented && !inTextarea && !inOtherInput && !importOpen && current) {
        e.preventDefault(); copyItem(current, false);
      } else if (e.key === 'Escape' && !e.defaultPrevented) {
        if (ctx.open) ctx.open = false;
        else if (importOpen) importOpen = false;
        else if (manageOpen) manageOpen = false;
        else if (deleteArmedKey || clearArmed) { deleteArmedKey = ''; clearArmed = false; }
        else if (hasFilters) { resetFilters(); searchEl?.blur(); }
        else if (document.activeElement === searchEl) searchEl?.blur();
        else postHost({ cmd: 'close' });
      }
    };
    const scheduleRefresh = () => {
      if (document.hidden || !window.tomoyo?.callPlugin) return;
      if (focusTimer) clearTimeout(focusTimer);
      focusTimer = setTimeout(() => { void reloadList(selectedKey); }, 250);
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('focus', scheduleRefresh);
    document.addEventListener('visibilitychange', scheduleRefresh);
    return () => {
      if (focusTimer) clearTimeout(focusTimer);
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('focus', scheduleRefresh);
      document.removeEventListener('visibilitychange', scheduleRefresh);
    };
  });
</script>

<div class="wb-shell">
  <ClipboardHeader
    {lang} itemCount={items.length} {total} {hasFilters} {captureEnabled}
    {manageOpen} {clearArmed} {topmostActive} {importOpen} bind:importJson
    onToggleManage={() => (manageOpen = !manageOpen)}
    onExportBackup={exportBackup}
    onOpenImport={() => { manageOpen = false; importOpen = true; }}
    onClearUnpinned={clearUnpinned}
    onOpenSettings={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.clipboard' })}
    onToggleTopmost={() => { topmostActive = !topmostActive; postHost({ cmd: 'toggle_pin_topmost' }); }}
    onClose={() => postHost({ cmd: 'close' })}
    onCloseImport={() => (importOpen = false)}
    onConfirmImport={() => { if (importJson.trim()) { void runMutation('import', { json: importJson.trim() }); importJson = ''; importOpen = false; } }}
  />

  <div class="cb-main">
    <ClipboardSidebar
      {typeFilter} {pinnedOnly} {timeFilter} {appFilter} {tagFilter} {counts} {apps} {tags}
      onSelectType={(tok) => { typeFilter = typeFilter === tok ? '' : tok; void reloadList(); }}
      onTogglePinned={() => { pinnedOnly = !pinnedOnly; void reloadList(); }}
      onSelectTime={(tok) => { timeFilter = timeFilter === tok ? '' : tok; void reloadList(); }}
      onSelectApp={(app) => { appFilter = app; void reloadList(); }}
      onSelectTag={(tag) => { tagFilter = tag; void reloadList(); }}
    />

    <ClipboardListPane
      {lang} {items} {selectedKey} {hasFilters} {pinnedOnly} {typeFilter} {timeFilter} {appFilter} {tagFilter}
      bind:query bind:searchEl {previewCache} fmtTime={fmtClipTime}
      onSearchInput={onSearchInput}
      onResetFilters={resetFilters}
      onClearPinnedOnly={() => { pinnedOnly = false; void reloadList(); }}
      onClearType={() => { typeFilter = ''; void reloadList(); }}
      onClearTime={() => { timeFilter = ''; void reloadList(); }}
      onClearApp={() => { appFilter = ''; void reloadList(); }}
      onClearTag={() => { tagFilter = ''; void reloadList(); }}
      onSelectKey={(k) => (selectedKey = k)}
      onCopyItem={(it) => copyItem(it, false)}
      onContextMenu={(e, it) => { selectedKey = it.key; ctx = { open: true, x: e.clientX, y: e.clientY, item: it }; }}
    />

    <ClipboardDetail
      {lang} {current} bind:draftText bind:draftTag bind:draftNote
      deleteArmed={Boolean(current && deleteArmedKey === current.key)}
      {previewCache} fmtTime={fmtClipTime}
      onCopy={copyItem} onPaste={pasteItem} onTranslate={translateItem} onPinDesktop={(it) => void pinDesktop(it)}
      onTogglePin={(k) => void runMutation('toggle_pin', { id_key: k })}
      onDelete={requestDelete} onSave={saveDetail}
    />
  </div>

  <WorkbenchFooter workbench="clipboard" toast={effectiveToast} hints={footerHints} />
</div>

<ContextMenu
  open={ctx.open} x={ctx.x} y={ctx.y} items={ctxItems}
  onselect={(id) => {
    const it = ctx.item;
    if (!it) return;
    if (id === 'copy') copyItem(it, false);
    else if (id === 'paste') pasteItem(it);
    else if (id === 'copy_path') { postHost({ cmd: 'copy_text', text: it.image_path || it.text || '' }); toast = wbPick(lang, '✓ 已复制路径文本', '✓ Copied file path'); }
    else if (id === 'single') copyItem(it, true);
    else if (id === 'translate') translateItem(it);
    else if (id === 'pin_desktop') void pinDesktop(it);
    else if (id === 'pin') void runMutation('toggle_pin', { id_key: it.key });
    else if (id === 'delete') requestDelete(it.key);
  }}
  onclose={() => (ctx.open = false)}
/>

<style>
  .cb-main { flex: 1; display: flex; min-height: 0; overflow: hidden; }
</style>
