<script lang="ts">
  import { RotateCcw } from '@lucide/svelte';
  import Button from '../../lib/ui/Button.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import type { ClipItem } from './clipTypes';
  import { wbPick, type WorkbenchLang } from './workbenchUx';

  interface Props {
    lang?: WorkbenchLang;
    items: ClipItem[];
    selectedKey: string;
    hasFilters: boolean;
    pinnedOnly: boolean;
    typeFilter: string;
    timeFilter: string;
    appFilter: string;
    tagFilter: string;
    query: string;
    searchEl?: HTMLInputElement;
    previewCache: Record<string, string>;
    fmtTime: (ts: number) => string;
    onSearchInput: () => void;
    onResetFilters: () => void;
    onClearPinnedOnly: () => void;
    onClearType: () => void;
    onClearTime: () => void;
    onClearApp: () => void;
    onClearTag: () => void;
    onSelectKey: (key: string) => void;
    onCopyItem: (item: ClipItem) => void;
    onContextMenu: (e: MouseEvent, item: ClipItem) => void;
  }

  let {
    lang = 'zh',
    items, selectedKey, hasFilters, pinnedOnly, typeFilter, timeFilter, appFilter, tagFilter,
    query = $bindable(), searchEl = $bindable(), previewCache, fmtTime,
    onSearchInput, onResetFilters, onClearPinnedOnly, onClearType, onClearTime,
    onClearApp, onClearTag, onSelectKey, onCopyItem, onContextMenu,
  }: Props = $props();

  const TYPE_LABELS_ZH: Record<string, string> = {
    '@text': '纯文本', '@img': '图片截图', '@link': '网址链接', '@file': '文件 / 路径', '@code': '代码', '@color': '色值',
  };
  const TYPE_LABELS_EN: Record<string, string> = {
    '@text': 'Text', '@img': 'Image', '@link': 'Link', '@file': 'Files / Paths', '@code': 'Code', '@color': 'Color',
  };
  const TIME_LABELS_ZH: Record<string, string> = { '@today': '今天', '@7d': '近 7 天', '@30d': '近 30 天' };
  const TIME_LABELS_EN: Record<string, string> = { '@today': 'Today', '@7d': '7 days', '@30d': '30 days' };
</script>

<section class="cb-list-pane">
  <div class="cb-search">
    <Input
      type="search"
      size="sm"
      bind:inputEl={searchEl}
      bind:value={query}
      placeholder={wbPick(lang, '搜索内容、备注或 #标签… (/ 或 Ctrl+F)', 'Search clips, notes, or #tags… (/ or Ctrl+F)')}
      oninput={onSearchInput}
    />
    {#if hasFilters}
      <div class="cb-chips">
        {#if pinnedOnly}<button type="button" class="fchip" onclick={onClearPinnedOnly}>{wbPick(lang, '仅置顶', 'Pinned')} ×</button>{/if}
        {#if typeFilter}
          <button type="button" class="fchip" onclick={onClearType}>
            {(lang === 'en' ? TYPE_LABELS_EN : TYPE_LABELS_ZH)[typeFilter] ?? typeFilter} ×
          </button>
        {/if}
        {#if timeFilter}
          <button type="button" class="fchip" onclick={onClearTime}>
            {(lang === 'en' ? TIME_LABELS_EN : TIME_LABELS_ZH)[timeFilter] ?? timeFilter} ×
          </button>
        {/if}
        {#if appFilter}<button type="button" class="fchip" onclick={onClearApp}>{wbPick(lang, `来自 ${appFilter}`, `From ${appFilter}`)} ×</button>{/if}
        {#if tagFilter}<button type="button" class="fchip" onclick={onClearTag}>#{tagFilter} ×</button>{/if}
        <button type="button" class="fchip reset" onclick={onResetFilters}><RotateCcw size={11} />{wbPick(lang, '重置', 'Reset')}</button>
      </div>
    {/if}
  </div>
  <div class="cb-scroll" role="listbox" aria-label={wbPick(lang, '剪贴板历史列表', 'Clipboard history')}>
    {#each items as it}
      <div
        role="option"
        aria-selected={it.key === selectedKey}
        tabindex="0"
        class="cb-card {it.key === selectedKey ? 'is-sel' : ''}"
        data-clip-key={it.key}
        onclick={() => onSelectKey(it.key)}
        ondblclick={() => onCopyItem(it)}
        onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onSelectKey(it.key); } }}
        oncontextmenu={(e) => { e.preventDefault(); onContextMenu(e, it); }}
      >
        <div class="cb-card-top">
          <span class="t-pill">{it.subtype.toUpperCase()}</span>
          <span class="cb-ts">{fmtTime(it.ts)}</span>
        </div>
        <div class="cb-prev">{it.pinned ? '★ ' : ''}{it.preview}</div>
        {#if it.kind === 'image' && (it.image_url || previewCache[it.key])}
          <img class="cb-thumb" src={it.image_url || previewCache[it.key]} alt="" loading="lazy" />
        {/if}
        <div class="cb-meta">
          {#if it.tag}<span class="t-pill">#{it.tag}</span>{/if}
          {#if it.source_app}<span>{it.source_app}</span>{/if}
          {#if it.note}<span>· {it.note}</span>{/if}
        </div>
      </div>
    {:else}
      <div class="wb-empty" data-wb-empty="clipboard-list">
        <div>
          {hasFilters
            ? wbPick(lang, '没有匹配的记录，可尝试清空筛选条件。', 'No matching items — try clearing active filters.')
            : wbPick(lang, '复制任意文本、图片或文件后将自动收录到这里。', 'Copied text, images, and files appear here automatically.')}
        </div>
        {#if hasFilters}
          <div style="margin-top:8px">
            <Button variant="secondary" size="sm" onclick={onResetFilters}>
              {wbPick(lang, '清空筛选条件', 'Clear filters')}
            </Button>
          </div>
        {/if}
      </div>
    {/each}
  </div>
</section>

<style>
  .cb-list-pane {
    width: 320px; flex-shrink: 0; border-right: 1px solid var(--border); background: var(--canvas);
    display: flex; flex-direction: column; min-height: 0;
  }
  .cb-search { padding: 8px 10px; border-bottom: 1px solid var(--border); background: var(--surface); display: flex; flex-direction: column; gap: 6px; }
  .cb-chips { display: flex; flex-wrap: wrap; gap: 4px; }
  .fchip {
    display: inline-flex; align-items: center; gap: 3px; height: 21px; padding: 0 7px; border-radius: 99px;
    border: 1px solid var(--accent); background: var(--accent-soft); color: var(--accent);
    font-family: inherit; font-size: 11px; cursor: pointer;
  }
  .fchip.reset { border-color: var(--border); background: var(--canvas); color: var(--text-secondary); margin-left: auto; }
  .fchip.reset:hover { color: var(--text); border-color: var(--border-strong); }
  .cb-scroll { flex: 1; overflow-y: auto; padding: 8px; display: flex; flex-direction: column; gap: 6px; }
  .cb-card {
    background: var(--surface); border: 1px solid var(--border); border-radius: 9px;
    padding: 8px 10px; cursor: pointer; transition: border-color 0.12s ease;
  }
  .cb-card:hover { border-color: var(--border-strong); }
  .cb-card.is-sel { border-color: var(--accent); box-shadow: 0 0 0 2px var(--ring); }
  .cb-card-top { display: flex; justify-content: space-between; align-items: center; margin-bottom: 5px; }
  .cb-ts { font-size: 11px; color: var(--muted); font-variant-numeric: tabular-nums; }
  .cb-prev { font-size: 12.5px; line-height: 1.45; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; word-break: break-word; }
  .cb-thumb { margin-top: 6px; max-height: 64px; max-width: 100%; border-radius: 5px; object-fit: cover; }
  .cb-meta { margin-top: 5px; display: flex; align-items: center; gap: 6px; font-size: 11px; color: var(--muted); flex-wrap: wrap; }
</style>
