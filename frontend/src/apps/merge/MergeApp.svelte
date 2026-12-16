<script lang="ts">
  import { onMount } from 'svelte';
  import { Check, Copy, Download, Layers, Maximize2, Minimize2, Pin, RefreshCw, Settings, X } from '@lucide/svelte';
  import { applyThemeClass, installErrorTelemetry, postHost } from '../../lib/ipc';
  import Button from '../../lib/ui/Button.svelte';
  import MergeSidebar from './MergeSidebar.svelte';
  import type {
    MergeExportResult, MergeImageItem, MergeOptions, MergePreviewResult, RecentClipboardImage,
  } from './types';

  const DEFAULT_OPTS: MergeOptions = {
    layout: 'vertical', align: 'fit', cols: 0, gap: 8, padding: 12, radius: 4, bg: '#FFFFFF', format: 'png',
  };

  let items = $state<MergeImageItem[]>([]);
  let opts = $state<MergeOptions>({ ...DEFAULT_OPTS });
  let previewUrl = $state('');
  let outDims = $state<[number, number]>([0, 0]);
  let actualZoom = $state(false);
  let busy = $state(false);
  let previewLoading = $state(false);
  let lastSavedPath = $state('');
  let toast = $state('拖入、粘贴 (Ctrl+V) 或添加至少 2 张图片开始拼接');
  let toastError = $state(false);
  let previewTimer: ReturnType<typeof setTimeout> | null = null;
  let previewSeq = 0;

  function setToast(msg: string, err = false) {
    toast = msg;
    toastError = err;
  }

  async function inspectAndAppend(paths: string[]) {
    const clean = paths.map((p) => p.trim()).filter(Boolean);
    if (!clean.length || !window.tomoyo?.callPlugin) return;
    busy = true;
    try {
      const res = await window.tomoyo.callPlugin<{ ok: boolean; items?: MergeImageItem[]; error?: string }>('inspect_images', { paths: clean });
      if (res?.ok && Array.isArray(res.items)) {
        const seen = new Set(items.map((x) => x.path));
        const next = [...items];
        for (const it of res.items) {
          if (!seen.has(it.path)) { next.push(it); seen.add(it.path); }
        }
        items = next;
        if (items.length >= 2) schedulePreview(0);
        else { previewUrl = ''; outDims = [0, 0]; }
      } else if (res?.error) {
        setToast(`加载图片失败：${res.error}`, true);
      }
    } catch (err) {
      setToast(`加载图片失败：${String(err)}`, true);
    } finally {
      busy = false;
    }
  }

  function schedulePreview(delayMs = 110) {
    if (previewTimer) clearTimeout(previewTimer);
    if (items.length < 2) { previewUrl = ''; outDims = [0, 0]; return; }
    previewTimer = setTimeout(() => { void refreshPreview(); }, delayMs);
  }

  async function refreshPreview() {
    if (items.length < 2 || !window.tomoyo?.callPlugin) return;
    const seq = ++previewSeq;
    previewLoading = true;
    try {
      const res = await window.tomoyo.callPlugin<MergePreviewResult>('render_preview', {
        paths: items.map((x) => x.path), ...opts, max_dim: 1120,
      });
      if (seq !== previewSeq) return;
      if (res?.ok && res.preview_data_url) {
        previewUrl = res.preview_data_url;
        outDims = [res.full_width, res.full_height];
        setToast(`实时预览就绪 · 输出预计 ${res.full_width}×${res.full_height} (${res.count} 张)`);
      } else if (res?.error) {
        setToast(`预览失败：${res.error}`, true);
      }
    } catch (err) {
      if (seq === previewSeq) setToast(`预览异常：${String(err)}`, true);
    } finally {
      if (seq === previewSeq) previewLoading = false;
    }
  }

  async function runExport(mode: 'copy_save' | 'copy_only' | 'save_reveal' | 'pin') {
    if (items.length < 2 || !window.tomoyo?.callPlugin || busy) return;
    busy = true;
    setToast('正在全分辨率合成图片…');
    try {
      const res = await window.tomoyo.callPlugin<MergeExportResult>('execute_merge', {
        paths: items.map((x) => x.path),
        ...opts,
        copy: true,
        save: mode !== 'copy_only',
        reveal: mode === 'save_reveal',
        pin: mode === 'pin',
      });
      if (res?.ok) {
        if (res.path) lastSavedPath = res.path;
        const kb = res.bytes ? ` · ${Math.max(1, Math.round(res.bytes / 1024))} KB` : '';
        setToast(
          mode === 'copy_only'
            ? `✓ 已复制拼接图 (${res.width}×${res.height}) 到剪贴板`
            : mode === 'pin'
              ? `✓ 已桌面贴图置顶并保存 (${res.width}×${res.height}${kb})`
              : `✓ 拼接完成 (${res.width}×${res.height}${kb}) · 已复制剪贴板并保存`
        );
      } else {
        setToast(`导出失败：${res?.error || '未知错误'}`, true);
      }
    } catch (err) {
      setToast(`导出异常：${String(err)}`, true);
    } finally {
      busy = false;
    }
  }

  function reorderItem(from: number, to: number) {
    if (from === to || from < 0 || to < 0 || from >= items.length || to >= items.length) return;
    const next = [...items];
    const [moved] = next.splice(from, 1);
    next.splice(to, 0, moved);
    items = next;
    schedulePreview(60);
  }

  function removeItem(idx: number) {
    items = items.filter((_, i) => i !== idx);
    schedulePreview(40);
  }

  function sortItems(mode: 'natural' | 'mtime' | 'reverse') {
    const next = [...items];
    if (mode === 'reverse') next.reverse();
    else if (mode === 'mtime') next.sort((a, b) => a.mtime_secs - b.mtime_secs);
    else next.sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }));
    items = next;
    schedulePreview(60);
  }

  async function stageBrowserFiles(files: FileList | File[] | null) {
    if (!files || !window.tomoyo?.callPlugin) return;
    busy = true;
    const staged: string[] = [];
    const errors: string[] = [];
    try {
      for (const f of Array.from(files)) {
        if (f.type && !f.type.startsWith('image/')) continue;
        if (f.size > 24 * 1024 * 1024) {
          errors.push(`${f.name || '图片'} 超过 24 MB 限制`);
          continue;
        }
        const dataUrl = await new Promise<string>((resolve) => {
          const rd = new FileReader();
          rd.onload = () => resolve(String(rd.result || ''));
          rd.onerror = () => resolve('');
          rd.readAsDataURL(f);
        });
        if (!dataUrl) { errors.push(`${f.name || '图片'} 读取失败`); continue; }
        const res = await window.tomoyo.callPlugin<{ ok: boolean; path?: string; error?: string }>('stage_image_data', { name: f.name, data_url: dataUrl });
        if (res?.ok && res.path) staged.push(res.path);
        else errors.push(res?.error || `${f.name || '图片'} 暂存失败`);
      }
      if (staged.length > 0) await inspectAndAppend(staged);
      if (errors.length > 0) setToast(`部分图片未添加：${errors[0]}`, true);
    } catch (err) {
      setToast(`添加图片失败：${String(err)}`, true);
    } finally {
      busy = false;
    }
  }

  async function importRecentScreenshots() {
    if (!window.tomoyo?.callPlugin) return;
    const res = await window.tomoyo.callPlugin<{ ok: boolean; items?: RecentClipboardImage[] }>('recent_clipboard_images', { limit: 4 });
    const paths = (res?.items || []).slice().reverse().map((x) => x.path);
    if (paths.length === 0) { setToast('暂无最近剪贴板截图记录'); return; }
    await inspectAndAppend(paths);
  }

  function parseInitialBoot(rawQuery: string) {
    try {
      const parsed = JSON.parse(rawQuery || '{}') as { paths?: string[]; layout?: MergeOptions['layout'] };
      if (parsed.layout === 'horizontal' || parsed.layout === 'grid' || parsed.layout === 'vertical') {
        opts = { ...opts, layout: parsed.layout };
      }
      if (Array.isArray(parsed.paths) && parsed.paths.length > 0) {
        void inspectAndAppend(parsed.paths);
      }
    } catch { /* ignore */ }
  }

  onMount(() => {
    applyThemeClass(window.tomoyo?.theme || 'light');
    installErrorTelemetry('merge_studio');
    parseInitialBoot(window.tomoyo?.initialQuery || '');
    window.tomoyo?.onEnter?.((action) => { if (action?.payload) parseInitialBoot(action.payload); });
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === 'Escape') { e.preventDefault(); postHost({ cmd: 'close' }); }
    else if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); void runExport('copy_save'); }
  }}
  onpaste={(e) => {
    const fl = e.clipboardData?.files;
    if (fl && fl.length > 0) { e.preventDefault(); void stageBrowserFiles(fl); }
  }}
/>

<div
  class="wb-shell"
  role="application"
  ondragover={(e) => e.preventDefault()}
  ondrop={(e) => { e.preventDefault(); if (e.dataTransfer?.files?.length) void stageBrowserFiles(e.dataTransfer.files); }}
>
  <header class="wb-head">
    <div style="display:flex;align-items:center;gap:8px;">
      <Layers size={15} />
      <strong style="font-size:13.5px;">Tomoyo 拼图工作台</strong>
      {#if outDims[0] > 0}
        <span class="mpill">{outDims[0]}×{outDims[1]} px · {items.length} 张</span>
      {/if}
    </div>
    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
      <Button variant="ghost" size="sm" disabled={items.length < 2 || busy} onclick={() => void refreshPreview()}><RefreshCw size={13} /> 刷新</Button>
      <Button variant="ghost" size="sm" disabled={!previewUrl} onclick={() => (actualZoom = !actualZoom)}>
        {#if actualZoom}<Minimize2 size={13} /> 适应窗{:else}<Maximize2 size={13} /> 100%{/if}
      </Button>
      <Button variant="ghost" size="sm" disabled={items.length < 2 || busy} onclick={() => void runExport('copy_only')}><Copy size={13} /> 仅复制</Button>
      <Button variant="ghost" size="sm" disabled={items.length < 2 || busy} onclick={() => void runExport('pin')}><Pin size={13} /> 合并并贴图</Button>
      <Button variant="ghost" size="sm" disabled={items.length < 2 || busy} onclick={() => void runExport('save_reveal')}><Download size={13} /> 保存并定位</Button>
      <Button variant="primary" size="sm" disabled={items.length < 2 || busy} onclick={() => void runExport('copy_save')}><Check size={13} /> 复制并保存</Button>
      <Button variant="icon" size="sm" title="截图与拼图设置" onclick={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.capture' })}><Settings size={14} /></Button>
      <Button variant="icon" size="sm" title="关闭 (Esc)" onclick={() => postHost({ cmd: 'close' })}><X size={14} /></Button>
    </div>
  </header>

  <main class="mmain">
    <MergeSidebar
      {items} {opts} {busy}
      onReorder={reorderItem}
      onRemove={removeItem}
      onSort={sortItems}
      onPickFiles={(fl) => void stageBrowserFiles(fl)}
      onImportRecent={() => void importRecentScreenshots()}
      onClearAll={() => { items = []; previewUrl = ''; outDims = [0, 0]; setToast('拖入、粘贴 (Ctrl+V) 或添加至少 2 张图片开始拼接'); }}
      onUpdateOpts={(patch) => { opts = { ...opts, ...patch }; schedulePreview(90); }}
    />
    <section class="mcanvas" class:checker={opts.bg === 'transparent'}>
      {#if previewUrl}
        <div class="mprev-scroll">
          <img src={previewUrl} alt="拼图预览" class="mprev-img" class:actual={actualZoom} />
        </div>
        {#if previewLoading}<span class="mbadge">渲染中…</span>{/if}
      {:else}
        <div class="wb-empty">左侧添加至少 2 张图片，或直接把图片拖进 / Ctrl+V 粘贴到此处<br />支持竖向长图、横向宽图与宫格拼图</div>
      {/if}
    </section>
  </main>

  <footer class="wb-foot">
    <span class="wb-foot-toast" class:is-err={toastError}>{toast}</span>
    <span style="display:flex;align-items:center;gap:8px;">
      {#if lastSavedPath}
        <button type="button" class="mopen" onclick={() => postHost({ cmd: 'open_path', path: lastSavedPath })}>打开上次成品</button>
      {/if}
      <span>Ctrl+Enter 复制并保存 · Esc 关闭（关闭即释放内存）</span>
    </span>
  </footer>
</div>

<style>
  .mmain { flex: 1; min-height: 0; display: flex; gap: 12px; padding: 12px; overflow: hidden; }
  .mcanvas { flex: 1; min-width: 0; border: 1px solid var(--border); border-radius: 10px; background: var(--surface); position: relative; display: flex; align-items: center; justify-content: center; overflow: hidden; }
  .mcanvas.checker { background: repeating-conic-gradient(color-mix(in srgb, var(--border) 45%, transparent) 0% 25%, var(--surface) 0% 50%) 50% / 16px 16px; }
  .mprev-scroll { width: 100%; height: 100%; overflow: auto; display: flex; align-items: flex-start; justify-content: flex-start; padding: 14px; }
  .mprev-img { margin: auto; max-width: 100%; max-height: 100%; object-fit: contain; border-radius: 4px; box-shadow: 0 6px 24px rgba(0,0,0,0.12); }
  .mprev-img.actual { max-width: none; max-height: none; }
  .mpill { font-size: 11px; padding: 2px 8px; border-radius: 999px; border: 1px solid var(--border); color: var(--muted); }
  .mbadge { position: absolute; top: 10px; right: 12px; font-size: 11px; padding: 3px 9px; border-radius: 999px; background: var(--surface); border: 1px solid var(--border); color: var(--muted); }
  .mopen { border: none; background: transparent; color: var(--accent); cursor: pointer; font-size: 11.5px; text-decoration: underline; }
  .wb-foot-toast.is-err { color: #ef4444; }
</style>
