<script lang="ts">
  import { onMount } from 'svelte';
  import {
    Check, Copy, Download, Layers, Maximize2, Minimize2, Pin, RefreshCw,
    Settings, SlidersHorizontal, X,
  } from '@lucide/svelte';
  import { applyThemeClass, installErrorTelemetry, postHost } from '../../lib/ipc';
  import Button from '../../lib/ui/Button.svelte';
  import WorkbenchFooter from '../clipboard/WorkbenchFooter.svelte';
  import {
    buildMergeShortcuts, isTextEntryTarget, resolveWorkbenchLang, wbPick, type WorkbenchLang,
  } from '../clipboard/workbenchUx';
  import MergeSidebar from './MergeSidebar.svelte';
  import type {
    MergeExportResult, MergeImageItem, MergeOptions, MergePreviewResult, RecentClipboardImage,
  } from './types';

  let { lang: propLang }: { lang?: WorkbenchLang } = $props();
  let lang = $derived(resolveWorkbenchLang(propLang));

  const DEFAULT_OPTS: MergeOptions = {
    layout: 'vertical', align: 'fit', cols: 0, gap: 8, padding: 12, radius: 4, bg: '#FFFFFF', format: 'png',
  };

  let items = $state<MergeImageItem[]>([]);
  let opts = $state<MergeOptions>({ ...DEFAULT_OPTS });
  let previewUrl = $state('');
  let outDims = $state<[number, number]>([0, 0]);
  let actualZoom = $state(false);
  let moreExportOpen = $state(false);
  let spacingOpen = $state(false);
  let busy = $state(false);
  let previewLoading = $state(false);
  let lastSavedPath = $state('');
  let toast = $state('');
  let toastError = $state(false);
  let previewTimer: ReturnType<typeof setTimeout> | null = null;
  let previewSeq = 0;

  let effectiveToast = $derived(
    toast || wbPick(lang, '拖入或粘贴至少 2 张图片即可合成长图或宫格', 'Drop or paste at least 2 images to stitch together'),
  );
  let footerHints = $derived(
    buildMergeShortcuts({ lang, itemCount: items.length, hasOverlay: Boolean(moreExportOpen || actualZoom || spacingOpen) }),
  );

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
        setToast(`${wbPick(lang, '加载图片失败：', 'Failed to load images: ')}${res.error}`, true);
      }
    } catch (err) {
      setToast(`${wbPick(lang, '加载图片失败：', 'Failed to load images: ')}${String(err)}`, true);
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
        setToast(wbPick(
          lang,
          `预览就绪 · 预计输出 ${res.full_width}×${res.full_height} (${res.count} 张)`,
          `Preview ready · ${res.full_width}×${res.full_height} (${res.count} images)`,
        ));
      } else if (res?.error) {
        setToast(`${wbPick(lang, '预览失败：', 'Preview failed: ')}${res.error}`, true);
      }
    } catch (err) {
      if (seq === previewSeq) setToast(`${wbPick(lang, '预览异常：', 'Preview error: ')}${String(err)}`, true);
    } finally {
      if (seq === previewSeq) previewLoading = false;
    }
  }

  async function runExport(mode: 'copy_save' | 'copy_only' | 'save_reveal' | 'pin') {
    if (items.length < 2 || !window.tomoyo?.callPlugin || busy) return;
    moreExportOpen = false;
    busy = true;
    setToast(wbPick(lang, '正在全分辨率合成图片…', 'Rendering full-resolution stitched image…'));
    try {
      const res = await window.tomoyo.callPlugin<MergeExportResult>('execute_merge', {
        paths: items.map((x) => x.path), ...opts,
        copy: true, save: mode !== 'copy_only', reveal: mode === 'save_reveal', pin: mode === 'pin',
      });
      if (res?.ok) {
        if (res.path) lastSavedPath = res.path;
        const kb = res.bytes ? ` · ${Math.max(1, Math.round(res.bytes / 1024))} KB` : '';
        setToast(
          mode === 'copy_only'
            ? wbPick(lang, `✓ 已复制拼接图 (${res.width}×${res.height}) 到剪贴板`, `✓ Copied stitched image (${res.width}×${res.height})`)
            : mode === 'pin'
              ? wbPick(lang, `✓ 已桌面贴图置顶并保存 (${res.width}×${res.height}${kb})`, `✓ Pinned to desktop & saved (${res.width}×${res.height}${kb})`)
              : wbPick(lang, `✓ 拼接完成 (${res.width}×${res.height}${kb}) · 已复制并保存`, `✓ Stitched (${res.width}×${res.height}${kb}) · copied & saved`),
        );
      } else {
        setToast(`${wbPick(lang, '导出失败：', 'Export failed: ')}${res?.error || wbPick(lang, '未知错误', 'Unknown error')}`, true);
      }
    } catch (err) {
      setToast(`${wbPick(lang, '导出异常：', 'Export error: ')}${String(err)}`, true);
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
        if (f.size > 24 * 1024 * 1024) { errors.push(`${f.name || 'image'} > 24 MB`); continue; }
        const dataUrl = await new Promise<string>((resolve) => {
          const rd = new FileReader();
          rd.onload = () => resolve(String(rd.result || ''));
          rd.onerror = () => resolve('');
          rd.readAsDataURL(f);
        });
        if (!dataUrl) { errors.push(f.name || 'image'); continue; }
        const res = await window.tomoyo.callPlugin<{ ok: boolean; path?: string; error?: string }>('stage_image_data', { name: f.name, data_url: dataUrl });
        if (res?.ok && res.path) staged.push(res.path);
        else errors.push(res?.error || f.name || 'image');
      }
      if (staged.length > 0) await inspectAndAppend(staged);
      if (errors.length > 0) setToast(`${wbPick(lang, '部分图片未添加：', 'Skipped image: ')}${errors[0]}`, true);
    } catch (err) {
      setToast(`${wbPick(lang, '添加图片失败：', 'Add failed: ')}${String(err)}`, true);
    } finally {
      busy = false;
    }
  }

  async function importRecentScreenshots() {
    if (!window.tomoyo?.callPlugin) return;
    const res = await window.tomoyo.callPlugin<{ ok: boolean; items?: RecentClipboardImage[] }>('recent_clipboard_images', { limit: 4 });
    const paths = (res?.items || []).slice().reverse().map((x) => x.path);
    if (paths.length === 0) { setToast(wbPick(lang, '暂无最近剪贴板截图记录', 'No recent clipboard screenshots found')); return; }
    await inspectAndAppend(paths);
  }

  function parseInitialBoot(rawQuery: string) {
    try {
      const parsed = JSON.parse(rawQuery || '{}') as { paths?: string[]; layout?: MergeOptions['layout'] };
      if (parsed.layout === 'horizontal' || parsed.layout === 'grid' || parsed.layout === 'vertical') {
        opts = { ...opts, layout: parsed.layout };
      }
      if (Array.isArray(parsed.paths) && parsed.paths.length > 0) void inspectAndAppend(parsed.paths);
    } catch { /* ignore */ }
  }

  onMount(() => {
    applyThemeClass(window.tomoyo?.theme || 'light');
    installErrorTelemetry('merge_studio');
    parseInitialBoot(window.tomoyo?.initialQuery || '');
    window.tomoyo?.onEnter?.((action) => { if (action?.initial) return; if (action?.payload) parseInitialBoot(action.payload); });
  });
</script>

<svelte:window
  onkeydown={(e) => {
    const mod = e.ctrlKey || e.metaKey;
    if (e.key === 'Escape' && !e.defaultPrevented) {
      e.preventDefault();
      if (moreExportOpen) moreExportOpen = false;
      else if (spacingOpen) spacingOpen = false;
      else if (actualZoom) actualZoom = false;
      else postHost({ cmd: 'close' });
    } else if (mod && e.key === 'Enter' && items.length >= 2) {
      e.preventDefault();
      void runExport('copy_save');
    } else if (mod && !e.shiftKey && e.key.toLowerCase() === 'c' && !isTextEntryTarget(e.target) && items.length >= 2) {
      e.preventDefault();
      void runExport('copy_only');
    }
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
      <strong style="font-size:13.5px;">{wbPick(lang, 'Tomoyo 拼图工作台', 'Tomoyo Merge Studio')}</strong>
      {#if outDims[0] > 0}
        <span class="mpill">{outDims[0]}×{outDims[1]} px · {items.length} {wbPick(lang, '张', 'imgs')}</span>
      {/if}
    </div>
    <div style="display:flex;align-items:center;gap:6px;flex-wrap:wrap;">
      <Button variant="secondary" size="sm" disabled={items.length < 2 || busy} onclick={() => void runExport('copy_only')}>
        <Copy size={13} /> {wbPick(lang, '仅复制', 'Copy')}
      </Button>
      <Button variant="primary" size="sm" disabled={items.length < 2 || busy} onclick={() => void runExport('copy_save')}>
        <Check size={13} /> {wbPick(lang, '复制并保存', 'Copy & Save')}
      </Button>
      <div class="more-wrap">
        <Button variant="ghost" size="sm" active={moreExportOpen} onclick={() => (moreExportOpen = !moreExportOpen)}>
          <SlidersHorizontal size={13} /> {wbPick(lang, '更多', 'More')}
        </Button>
        <div class="merge-more-pop t-card" class:is-open={moreExportOpen} data-merge-more>
          <Button variant="ghost" size="sm" disabled={items.length < 2 || busy} onclick={() => void runExport('pin')}><Pin size={13} /> {wbPick(lang, '合并并贴图', 'Merge & Pin')}</Button>
          <Button variant="ghost" size="sm" disabled={items.length < 2 || busy} onclick={() => void runExport('save_reveal')}><Download size={13} /> {wbPick(lang, '保存并定位', 'Save & Reveal')}</Button>
          <Button variant="ghost" size="sm" disabled={items.length < 2 || busy} onclick={() => { moreExportOpen = false; void refreshPreview(); }}><RefreshCw size={13} /> {wbPick(lang, '刷新预览', 'Refresh')}</Button>
          <Button variant="ghost" size="sm" disabled={!previewUrl} onclick={() => { actualZoom = !actualZoom; moreExportOpen = false; }}>
            {#if actualZoom}<Minimize2 size={13} /> {wbPick(lang, '适应窗', 'Fit window')}{:else}<Maximize2 size={13} /> 100%{/if}
          </Button>
        </div>
      </div>
      <Button variant="icon" size="sm" title={wbPick(lang, '截图与拼图设置', 'Capture & merge settings')} onclick={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.capture' })}><Settings size={14} /></Button>
      <Button variant="icon" size="sm" title={wbPick(lang, '关闭 (Esc)', 'Close (Esc)')} onclick={() => postHost({ cmd: 'close' })}><X size={14} /></Button>
    </div>
  </header>

  <main class="mmain">
    <MergeSidebar
      {lang} {items} {opts} {busy} bind:spacingOpen
      onReorder={reorderItem}
      onRemove={(idx) => { items = items.filter((_, i) => i !== idx); schedulePreview(40); }}
      onSort={sortItems}
      onPickFiles={(fl) => void stageBrowserFiles(fl)}
      onImportRecent={() => void importRecentScreenshots()}
      onClearAll={() => { items = []; previewUrl = ''; outDims = [0, 0]; setToast(''); }}
      onUpdateOpts={(patch) => { opts = { ...opts, ...patch }; schedulePreview(90); }}
    />
    <section class="mcanvas" class:checker={opts.bg === 'transparent'}>
      {#if previewUrl}
        <div class="mprev-scroll">
          <img src={previewUrl} alt={wbPick(lang, '拼图预览', 'Merge preview')} class="mprev-img" class:actual={actualZoom} />
        </div>
        {#if previewLoading}<span class="mbadge">{wbPick(lang, '渲染中…', 'Rendering…')}</span>{/if}
      {:else}
        <div class="wb-empty" data-wb-empty="merge-canvas">
          {items.length === 1
            ? wbPick(lang, '已添加 1 张图片，再添加 1 张即可实时预览拼接效果。', '1 image ready — add 1 more to preview the stitched image.')
            : wbPick(lang, '拖入或按 Ctrl+V 粘贴至少 2 张图片，即可生成长图或宫格拼图。', 'Drop or press Ctrl+V to paste at least 2 images to stitch together.')}
        </div>
      {/if}
    </section>
  </main>

  <WorkbenchFooter
    workbench="merge"
    toast={effectiveToast}
    {toastError}
    hints={footerHints}
    extraActionLabel={lastSavedPath ? wbPick(lang, '打开上次成品', 'Open last output') : ''}
    onExtraAction={() => postHost({ cmd: 'open_path', path: lastSavedPath })}
  />
</div>

<style>
  .more-wrap { position: relative; }
  .merge-more-pop {
    display: none; position: absolute; right: 0; top: calc(100% + 6px); z-index: 50;
    padding: 6px; min-width: 156px; flex-direction: column; align-items: stretch; gap: 3px;
    box-shadow: var(--shadow-pop);
  }
  .merge-more-pop.is-open { display: flex; }
  .mmain { flex: 1; min-height: 0; display: flex; gap: 12px; padding: 12px; overflow: hidden; }
  .mcanvas { flex: 1; min-width: 0; border: 1px solid var(--border); border-radius: 10px; background: var(--surface); position: relative; display: flex; align-items: center; justify-content: center; overflow: hidden; }
  .mcanvas.checker { background: repeating-conic-gradient(color-mix(in srgb, var(--border) 45%, transparent) 0% 25%, var(--surface) 0% 50%) 50% / 16px 16px; }
  .mprev-scroll { width: 100%; height: 100%; overflow: auto; display: flex; align-items: flex-start; justify-content: flex-start; padding: 14px; }
  .mprev-img { margin: auto; max-width: 100%; max-height: 100%; object-fit: contain; border-radius: 4px; box-shadow: 0 6px 24px rgba(0,0,0,0.12); }
  .mprev-img.actual { max-width: none; max-height: none; }
  .mpill { font-size: 11px; padding: 2px 8px; border-radius: 999px; border: 1px solid var(--border); color: var(--muted); }
  .mbadge { position: absolute; top: 10px; right: 12px; font-size: 11px; padding: 3px 9px; border-radius: 999px; background: var(--surface); border: 1px solid var(--border); color: var(--muted); }
</style>
