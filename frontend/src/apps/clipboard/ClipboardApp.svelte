<script lang="ts">
  import { onMount } from 'svelte';
  import { Download, Pin, Settings, Upload, X } from '@lucide/svelte';
  import { applyThemeClass, installErrorTelemetry, postHost } from '../../lib/ipc';
  import type { ContextMenuItem } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import ContextMenu from '../../lib/ui/ContextMenu.svelte';
  import ClipboardDetail from './ClipboardDetail.svelte';
  import ClipboardListPane from './ClipboardListPane.svelte';
  import ClipboardSidebar from './ClipboardSidebar.svelte';
  import {
    EMPTY_COUNTS, type AppCount, type ClipBoot, type ClipCounts, type ClipItem, type ClipMutateRes, type TagCount,
  } from './clipTypes';

  const initialBoot = (window.__TOMOYO_CLIP_INIT__ ?? {}) as ClipBoot;

  let items = $state<ClipItem[]>(initialBoot.items || []);
  let tags = $state<TagCount[]>(initialBoot.tags || []);
  let apps = $state<AppCount[]>(initialBoot.apps || []);
  let counts = $state<ClipCounts>(initialBoot.counts ?? EMPTY_COUNTS);
  let total = $state(initialBoot.total ?? (initialBoot.items?.length || 0));
  let captureEnabled = $state(initialBoot.capture_enabled !== false);
  let typeFilter = $state('');
  let pinnedOnly = $state(false);
  let timeFilter = $state('');
  let appFilter = $state('');
  let tagFilter = $state('');
  let query = $state('');
  let selectedKey = $state(initialBoot.focus_key || initialBoot.items?.[0]?.key || '');
  let draftText = $state('');
  let draftTag = $state('');
  let draftNote = $state('');
  let clearArmed = $state(false);
  let deleteArmedKey = $state('');
  let topmostActive = $state(false);
  let importOpen = $state(false);
  let importJson = $state('');
  let toast = $state('剪贴板工作台就绪 · Ctrl+F 搜索 · 支持类型/时间/应用/标签多维叠加筛选');
  let ctx = $state<{ open: boolean; x: number; y: number; item: ClipItem | null }>({ open: false, x: 0, y: 0, item: null });
  let searchEl: HTMLInputElement | undefined = $state();
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let focusTimer: ReturnType<typeof setTimeout> | null = null;
  let previewCache = $state<Record<string, string>>({});

  let current = $derived(items.find((i) => i.key === selectedKey) ?? null);
  let hasFilters = $derived(
    Boolean(typeFilter || pinnedOnly || timeFilter || appFilter || tagFilter || query.trim()),
  );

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

  function fmtTime(ts: number): string {
    if (!ts) return '-';
    const d = new Date(ts * 1000);
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function composeFilterQuery(): string {
    return [
      pinnedOnly ? '@pin' : '',
      typeFilter,
      timeFilter,
      appFilter ? `@app:${appFilter}` : '',
      tagFilter ? `#${tagFilter}` : '',
      query.trim(),
    ].filter(Boolean).join(' ');
  }

  async function reloadList(focusKey?: string) {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const d = await window.tomoyo.callPlugin<ClipBoot>('list', {
        query: composeFilterQuery(),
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
      toast = `✗ 加载剪贴板失败：${String(err)}`;
    }
  }

  function resetFilters() {
    typeFilter = '';
    pinnedOnly = false;
    timeFilter = '';
    appFilter = '';
    tagFilter = '';
    query = '';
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
      if (msg?.ok === false) toast = `✗ ${msg.message || '操作失败'}`;
      else if (msg?.action === 'update') toast = '✓ 已保存修改并同步剪贴板库';
      else if (msg?.action === 'delete') toast = '✓ 已删除记录';
      else if (msg?.action === 'clear') toast = `✓ 已清理 ${msg.count || 0} 条非置顶记录`;
      else if (msg?.action === 'import') toast = `✓ 已导入 ${msg.count || 0} 条记录`;
      else if (msg?.action === 'pin') toast = msg.pinned ? '★ 已置顶收藏' : '已取消置顶';
      await reloadList();
    } catch (err) {
      toast = `✗ 操作失败：${String(err)}`;
    }
  }

  function saveDetail() {
    if (!current) return;
    void runMutation('update', {
      id_key: current.key,
      text: current.kind === 'text' ? draftText : null,
      tag: draftTag.trim(),
      note: draftNote.trim(),
    });
  }

  async function exportBackup() {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const res = await window.tomoyo.callPlugin<{ json?: string }>('export', {});
      postHost({ cmd: 'copy_text', text: String(res?.json || '[]') });
      toast = '✓ JSON 备份已复制到剪贴板';
    } catch (err) {
      toast = `✗ 导出失败：${String(err)}`;
    }
  }

  function copyItem(it: ClipItem | null, singleLine = false) {
    if (!it) return;
    if (it.kind === 'image' && it.image_path) {
      postHost({ cmd: 'copy_image', path: it.image_path });
      toast = '✓ 已复制图片到剪贴板';
      return;
    }
    if (it.kind === 'files' && !singleLine) {
      const paths = it.files?.length
        ? it.files
        : (it.text || '').split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
      if (paths.length) {
        postHost({ cmd: 'copy_files', paths });
        toast = `✓ 已复制 ${paths.length} 个文件到剪贴板`;
        return;
      }
    }
    let txt = it.key === current?.key ? draftText : (it.text || '');
    if (singleLine) txt = txt.split(/\s+/).filter(Boolean).join(' ');
    postHost({ cmd: 'copy_text', text: txt });
    toast = singleLine ? '✓ 已复制单行纯文本' : '✓ 已复制到剪贴板';
  }

  function translateItem(it: ClipItem | null) {
    if (!it || it.kind !== 'text') return;
    const txt = (it.key === current?.key ? draftText : (it.text || '')).trim();
    if (!txt) return;
    postHost({ cmd: 'open_plugin_ui', plugin_id: 'dev.tomoyo.translate', query: txt });
    toast = `已发送 ${txt.length} 字到 Tomoyo 翻译`;
  }

  function clearUnpinned() {
    if (!clearArmed) {
      clearArmed = true;
      setTimeout(() => { clearArmed = false; }, 3500);
      return;
    }
    clearArmed = false;
    void runMutation('clear_unpinned');
  }

  function requestDelete(key: string) {
    if (deleteArmedKey !== key) {
      deleteArmedKey = key;
      toast = '再次点击删除以确认（3.5 秒后自动取消）';
      setTimeout(() => { if (deleteArmedKey === key) deleteArmedKey = ''; }, 3500);
      return;
    }
    deleteArmedKey = '';
    void runMutation('delete', { id_key: key });
  }

  let ctxItems = $derived.by<ContextMenuItem[]>(() => {
    const it = ctx.item;
    if (!it) return [];
    const list: ContextMenuItem[] = [
      { id: 'copy', label: it.kind === 'image' ? '复制图片到剪贴板' : it.kind === 'files' ? '复制文件对象' : '复制内容', shortcut: '双击' },
    ];
    if (it.kind === 'image' && it.image_path) {
      list.push({ id: 'copy_path', label: '复制图片路径' });
    } else if (it.kind === 'files') {
      list.push({ id: 'copy_path', label: '复制路径文本' });
    }
    list.push(
      { id: 'single', label: '合并单行复制', disabled: it.kind === 'image' },
      { id: 'translate', label: '发送到多源翻译', disabled: it.kind !== 'text' },
      { id: 'pin', label: it.pinned ? '取消置顶' : '置顶收藏', checked: it.pinned },
      { id: 'sep', label: '', separator: true },
      { id: 'delete', label: deleteArmedKey === it.key ? '再次点击确认删除' : '删除记录', danger: true },
    );
    return list;
  });

  function onCtxSelect(id: string) {
    const it = ctx.item;
    if (!it) return;
    if (id === 'copy') copyItem(it, false);
    else if (id === 'copy_path') {
      postHost({ cmd: 'copy_text', text: it.image_path || it.text || '' });
      toast = '✓ 已复制路径文本';
    } else if (id === 'single') copyItem(it, true);
    else if (id === 'translate') translateItem(it);
    else if (id === 'pin') void runMutation('toggle_pin', { id_key: it.key });
    else if (id === 'delete') requestDelete(it.key);
  }

  onMount(() => {
    installErrorTelemetry('clip_workbench');
    applyThemeClass(initialBoot.theme || window.tomoyo?.theme || 'dark');
    if (window.tomoyo?.callPlugin && !initialBoot.items) {
      void reloadList(window.tomoyo.initialQuery || '');
    }
    window.tomoyo?.onEnter?.((action) => { void reloadList(action?.payload || ''); });

    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const inTextarea = target?.tagName === 'TEXTAREA';
      const inOtherInput = target?.tagName === 'INPUT' && target !== searchEl;
      if (e.ctrlKey && e.key.toLowerCase() === 'f') {
        e.preventDefault(); searchEl?.focus(); searchEl?.select();
      } else if (e.ctrlKey && e.key.toLowerCase() === 's') {
        e.preventDefault(); saveDetail();
      } else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 't') {
        e.preventDefault(); topmostActive = !topmostActive; postHost({ cmd: 'toggle_pin_topmost' });
      } else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && !inTextarea && !inOtherInput && !importOpen && items.length > 0) {
        e.preventDefault();
        const curIdx = items.findIndex((i) => i.key === selectedKey);
        const delta = e.key === 'ArrowDown' ? 1 : -1;
        selectedKey = items[curIdx < 0 ? 0 : (curIdx + delta + items.length) % items.length].key;
        document.querySelector(`[data-clip-key="${CSS.escape(selectedKey)}"]`)?.scrollIntoView({ block: 'nearest' });
      } else if (e.key === 'Enter' && !inTextarea && !inOtherInput && !importOpen && current) {
        e.preventDefault(); copyItem(current, false);
      } else if (e.key === 'Escape' && !e.defaultPrevented) {
        if (importOpen) importOpen = false;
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
  <header class="wb-head">
    <div class="cb-head-l">
      <strong>剪贴板工作台</strong>
      <span class="t-pill">{items.length}{hasFilters ? ` / ${total}` : ''} 条</span>
      <span class="t-pill" style:color={captureEnabled ? 'var(--ok)' : 'var(--warn)'}>{captureEnabled ? '采集中' : '已暂停'}</span>
    </div>
    <div class="cb-head-r">
      <Button variant="secondary" size="sm" onclick={exportBackup}><Download size={13} />导出 JSON</Button>
      <Button variant="secondary" size="sm" onclick={() => (importOpen = true)}><Upload size={13} />导入</Button>
      <Button variant="danger" size="sm" onclick={clearUnpinned}>{clearArmed ? '确认清空' : '清空非置顶'}</Button>
      <Button variant="icon" size="sm" title="剪贴板插件设置" onclick={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.clipboard' })}><Settings size={14} /></Button>
      <Button variant="icon" size="sm" active={topmostActive} title="置顶 (Ctrl+Shift+T)" onclick={() => { topmostActive = !topmostActive; postHost({ cmd: 'toggle_pin_topmost' }); }}><Pin size={14} /></Button>
      <Button variant="icon" size="sm" title="关闭" onclick={() => postHost({ cmd: 'close' })}><X size={14} /></Button>
    </div>
  </header>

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
      {items} {selectedKey} {hasFilters} {pinnedOnly} {typeFilter} {timeFilter} {appFilter} {tagFilter}
      bind:query bind:searchEl {previewCache} {fmtTime}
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
      {current} bind:draftText bind:draftTag bind:draftNote deleteArmed={Boolean(current && deleteArmedKey === current.key)} {previewCache} {fmtTime}
      onCopy={copyItem}
      onTranslate={translateItem}
      onTogglePin={(k) => void runMutation('toggle_pin', { id_key: k })}
      onDelete={requestDelete}
      onSave={saveDetail}
    />
  </div>

  <footer class="wb-foot">
    <span class="wb-foot-toast">{toast}</span>
    <span>Ctrl+F 搜索 · ↑↓ 切换 · Enter/双击复制 · Ctrl+S 保存 · Esc 退出</span>
  </footer>
</div>

{#if importOpen}
  <div class="modal-bg">
    <div class="t-card modal-box">
      <div class="det-head" style="border-bottom:1px solid var(--border);padding-bottom:10px">
        <strong>导入 JSON 剪贴板备份</strong>
        <Button variant="icon" size="sm" onclick={() => (importOpen = false)}><X size={14} /></Button>
      </div>
      <textarea class="modal-ta" bind:value={importJson} placeholder="粘贴导出的 JSON 数组…"></textarea>
      <div style="display:flex;justify-content:flex-end;gap:8px">
        <Button variant="secondary" size="sm" onclick={() => (importOpen = false)}>取消</Button>
        <Button variant="primary" size="sm" onclick={() => { if (importJson.trim()) { void runMutation('import', { json: importJson.trim() }); importJson = ''; importOpen = false; } }}>确认导入</Button>
      </div>
    </div>
  </div>
{/if}

<ContextMenu open={ctx.open} x={ctx.x} y={ctx.y} items={ctxItems} onselect={onCtxSelect} onclose={() => (ctx.open = false)} />

<style>
  .cb-head-l, .cb-head-r { display: flex; align-items: center; gap: 7px; }
  .cb-main { flex: 1; display: flex; min-height: 0; overflow: hidden; }
  .det-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--border); flex-wrap: wrap; }
  .modal-bg { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.45); display: grid; place-items: center; z-index: 90; }
  .modal-box { width: 520px; max-width: 92vw; padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
  .modal-ta {
    width: 100%; height: 180px; border: 1px solid var(--border); border-radius: 8px; padding: 10px;
    background: var(--canvas); color: var(--text); font-family: var(--font-mono); font-size: 12px; outline: none;
  }
</style>
