<script lang="ts">
  import { ArrowDown, ArrowUp, Columns3, FolderPlus, Grid2x2, Rows3, Sparkles, Trash2 } from '@lucide/svelte';
  import Button from '../../lib/ui/Button.svelte';
  import type { MergeImageItem, MergeOptions } from './types';

  interface Props {
    items: MergeImageItem[];
    opts: MergeOptions;
    busy: boolean;
    onReorder: (from: number, to: number) => void;
    onRemove: (index: number) => void;
    onSort: (mode: 'natural' | 'mtime' | 'reverse') => void;
    onPickFiles: (files: FileList | null) => void;
    onImportRecent: () => void;
    onClearAll: () => void;
    onUpdateOpts: (patch: Partial<MergeOptions>) => void;
  }

  let {
    items, opts, busy, onReorder, onRemove, onSort, onPickFiles,
    onImportRecent, onClearAll, onUpdateOpts,
  }: Props = $props();

  let fileInp: HTMLInputElement | undefined = $state();
  let dragIdx = $state<number | null>(null);
  const BG_SWATCHES = [
    { val: '#FFFFFF', label: '纯白' },
    { val: '#F3F4F6', label: '浅灰' },
    { val: '#14171F', label: '深黑' },
    { val: 'transparent', label: '透明' },
  ];

  function fmtSize(b: number): string {
    return b >= 1048576 ? `${(b / 1048576).toFixed(1)}M` : b >= 1024 ? `${Math.max(1, Math.round(b / 1024))}K` : `${b}B`;
  }
</script>

<aside class="mside">
  <div class="mcard">
    <div class="mrow-head">
      <span class="mtitle">图片列表 ({items.length})</span>
      <div class="mmini-btns">
        <button type="button" class="mchip" onclick={() => onSort('natural')} title="按文件名自然排序">自然序</button>
        <button type="button" class="mchip" onclick={() => onSort('mtime')} title="按修改时间排序">时间序</button>
        <button type="button" class="mchip" onclick={() => onSort('reverse')} title="反转当前顺序">反序</button>
        {#if items.length > 0}<button type="button" class="mchip danger" onclick={onClearAll}>清空</button>{/if}
      </div>
    </div>
    <div class="madd-row">
      <input bind:this={fileInp} type="file" accept="image/*" multiple hidden onchange={(e) => { const f = e.currentTarget.files; onPickFiles(f); e.currentTarget.value = ''; }} />
      <Button variant="ghost" size="sm" onclick={() => fileInp?.click()}><FolderPlus size={13} /> 添加图片</Button>
      <Button variant="ghost" size="sm" disabled={busy} onclick={onImportRecent}><Sparkles size={13} /> 最近截图</Button>
    </div>
    <div class="mlist" role="list">
      {#each items as item, idx (item.path + idx)}
        <div
          class="mitem" class:is-dragging={dragIdx === idx}
          draggable="true"
          role="listitem"
          ondragstart={() => (dragIdx = idx)}
          ondragover={(e) => e.preventDefault()}
          ondrop={() => { if (dragIdx !== null && dragIdx !== idx) onReorder(dragIdx, idx); dragIdx = null; }}
          ondragend={() => (dragIdx = null)}
        >
          <span class="mnum">{idx + 1}</span>
          {#if item.thumb_data_url}
            <img src={item.thumb_data_url} alt={item.name} class="mthumb" />
          {:else}
            <div class="mthumb placeholder">IMG</div>
          {/if}
          <div class="minfo">
            <div class="mname" title={item.path}>{item.name}</div>
            <div class="mmeta">{item.width > 0 ? `${item.width}×${item.height}` : '未知'} · {fmtSize(item.bytes)}</div>
          </div>
          <div class="macts">
            <button type="button" class="micon" disabled={idx === 0} onclick={() => onReorder(idx, idx - 1)} title="上移"><ArrowUp size={12} /></button>
            <button type="button" class="micon" disabled={idx === items.length - 1} onclick={() => onReorder(idx, idx + 1)} title="下移"><ArrowDown size={12} /></button>
            <button type="button" class="micon danger" onclick={() => onRemove(idx)} title="移除"><Trash2 size={12} /></button>
          </div>
        </div>
      {/each}
      {#if items.length === 0}
        <div class="wb-empty">拖入或粘贴图片 (Ctrl+V)<br />至少 2 张即可开始拼图</div>
      {/if}
    </div>
  </div>

  <div class="mcard mopts">
    <div class="mrow-head"><span class="mtitle">拼接布局</span></div>
    <div class="mseg">
      <button type="button" class:active={opts.layout === 'vertical'} onclick={() => onUpdateOpts({ layout: 'vertical' })}><Rows3 size={13} /> 竖向长图</button>
      <button type="button" class:active={opts.layout === 'horizontal'} onclick={() => onUpdateOpts({ layout: 'horizontal' })}><Columns3 size={13} /> 横向宽图</button>
      <button type="button" class:active={opts.layout === 'grid'} onclick={() => onUpdateOpts({ layout: 'grid' })}><Grid2x2 size={13} /> 网格宫格</button>
    </div>

    {#if opts.layout === 'grid'}
      <div class="mrow">
        <span class="mlbl">列数</span>
        <div class="mmini-btns">
          {#each [[0, '自动'], [2, '2 列'], [3, '3 列'], [4, '4 列']] as [c, lbl]}
            <button type="button" class="mchip" class:active={opts.cols === c} onclick={() => onUpdateOpts({ cols: Number(c) })}>{lbl}</button>
          {/each}
        </div>
      </div>
    {/if}

    <div class="mrow">
      <span class="mlbl">缩放对齐</span>
      <div class="mmini-btns">
        <button type="button" class="mchip" class:active={opts.align === 'fit'} onclick={() => onUpdateOpts({ align: 'fit' })}>统一边宽</button>
        <button type="button" class="mchip" class:active={opts.align === 'center'} onclick={() => onUpdateOpts({ align: 'center' })}>原图居中</button>
      </div>
    </div>

    <label class="mslider"><span>间距 {opts.gap} px</span><input type="range" min="0" max="48" step="2" value={opts.gap} oninput={(e) => onUpdateOpts({ gap: Number(e.currentTarget.value) })} /></label>
    <label class="mslider"><span>外边距 {opts.padding} px</span><input type="range" min="0" max="48" step="2" value={opts.padding} oninput={(e) => onUpdateOpts({ padding: Number(e.currentTarget.value) })} /></label>
    <label class="mslider"><span>圆角 {opts.radius} px</span><input type="range" min="0" max="32" step="2" value={opts.radius} oninput={(e) => onUpdateOpts({ radius: Number(e.currentTarget.value) })} /></label>

    <div class="mrow">
      <span class="mlbl">背景</span>
      <div class="mmini-btns">
        {#each BG_SWATCHES as sw}
          <button
            type="button"
            class="mchip"
            class:active={opts.bg === sw.val}
            disabled={sw.val === 'transparent' && opts.format === 'jpg'}
            title={sw.val === 'transparent' && opts.format === 'jpg' ? 'JPG 格式不支持透明背景' : sw.label}
            onclick={() => onUpdateOpts({ bg: sw.val })}
          >
            <span class="mswatch" style:background={sw.val === 'transparent' ? 'repeating-conic-gradient(#cbd5e1 0% 25%, #fff 0% 50%) 50%/8px 8px' : sw.val}></span>
            {sw.label}
          </button>
        {/each}
      </div>
    </div>

    <div class="mrow">
      <span class="mlbl">导出格式</span>
      <div class="mmini-btns">
        <button type="button" class="mchip" class:active={opts.format === 'png'} onclick={() => onUpdateOpts({ format: 'png' })}>PNG 无损</button>
        <button type="button" class="mchip" class:active={opts.format === 'jpg'} onclick={() => onUpdateOpts(opts.bg === 'transparent' ? { format: 'jpg', bg: '#FFFFFF' } : { format: 'jpg' })}>JPG 轻量</button>
      </div>
    </div>
  </div>
</aside>

<style>
  .mside { width: 320px; flex-shrink: 0; display: flex; flex-direction: column; gap: 10px; overflow: hidden; }
  .mcard { background: var(--surface); border: 1px solid var(--border); border-radius: 10px; padding: 10px; display: flex; flex-direction: column; gap: 8px; }
  .mcard:first-child { flex: 1; min-height: 0; }
  .mrow-head, .mrow { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
  .mtitle { font-size: 12.5px; font-weight: 600; color: var(--text); }
  .mlbl { font-size: 11.5px; color: var(--muted); }
  .madd-row { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
  .mlist { flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 6px; padding-right: 2px; }
  .mitem { display: flex; align-items: center; gap: 8px; padding: 6px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg); cursor: grab; }
  .mitem.is-dragging { opacity: 0.45; }
  .mnum { font-size: 11px; color: var(--muted); width: 14px; text-align: center; flex-shrink: 0; }
  .mthumb { width: 36px; height: 36px; object-fit: cover; border-radius: 5px; background: var(--surface); border: 1px solid var(--border); flex-shrink: 0; }
  .mthumb.placeholder { display: flex; align-items: center; justify-content: center; font-size: 10px; color: var(--muted); }
  .minfo { flex: 1; min-width: 0; }
  .mname { font-size: 12px; font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mmeta { font-size: 10.5px; color: var(--muted); }
  .macts { display: flex; gap: 2px; }
  .micon { width: 22px; height: 22px; border-radius: 5px; border: 1px solid transparent; background: transparent; color: var(--muted); display: inline-flex; align-items: center; justify-content: center; cursor: pointer; }
  .micon:hover:not(:disabled) { background: var(--surface); color: var(--text); border-color: var(--border); }
  .micon:disabled { opacity: 0.35; cursor: default; }
  .mmini-btns { display: flex; flex-wrap: wrap; gap: 4px; }
  .mchip { font-size: 11px; padding: 3px 7px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg); color: var(--text); cursor: pointer; display: inline-flex; align-items: center; gap: 4px; }
  .mchip:disabled { opacity: 0.4; cursor: not-allowed; }
  .mchip.active { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 14%, transparent); font-weight: 600; }
  .mchip.danger:hover, .micon.danger:hover { color: #ef4444; }
  .mseg { display: grid; grid-template-columns: repeat(3, 1fr); gap: 4px; }
  .mseg button { padding: 6px 4px; border-radius: 7px; border: 1px solid var(--border); background: var(--bg); color: var(--text); font-size: 11.5px; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; gap: 4px; }
  .mseg button.active { background: var(--accent); color: #fff; border-color: var(--accent); font-weight: 600; }
  .mslider { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 11.5px; color: var(--muted); }
  .mslider input { width: 145px; accent-color: var(--accent); }
  .mswatch { width: 10px; height: 10px; border-radius: 3px; border: 1px solid var(--border); display: inline-block; }
</style>
