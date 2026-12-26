<script lang="ts">
  import { Star } from '@lucide/svelte';
  import { wbPick, type WorkbenchLang } from '../clipboard/workbenchUx';
  import type { NoteItem } from './types';

  interface Props {
    lang?: WorkbenchLang;
    hasFilter?: boolean;
    notes: NoteItem[];
    selectedFile: string;
    relTime: (ts: number, lang?: WorkbenchLang) => string;
    onSelectNote: (fileName: string) => void;
    onContextMenu: (e: MouseEvent, item: NoteItem) => void;
  }

  let { lang = 'zh', hasFilter = false, notes, selectedFile, relTime, onSelectNote, onContextMenu }: Props = $props();
</script>

<section class="na-list">
  <div class="na-scroll" role="listbox" aria-label={wbPick(lang, '备忘录列表', 'Notes list')}>
    {#each notes as item}
      <div
        role="option"
        aria-selected={item.file_name === selectedFile}
        tabindex="0"
        class="na-card {item.file_name === selectedFile ? 'is-sel' : ''}"
        data-note-file={item.file_name}
        onclick={() => onSelectNote(item.file_name)}
        onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onSelectNote(item.file_name); } }}
        oncontextmenu={(e) => { e.preventDefault(); onContextMenu(e, item); }}
      >
        <div class="na-ctop">
          <span class="na-ctitle">
            {#if item.pinned}<Star size={12} class="na-pin" />{/if}
            {item.title}
          </span>
          <span class="na-cts">{relTime(item.modified_secs, lang)}</span>
        </div>
        <div class="na-csnip">{item.snippet}</div>
        {#if item.tags.length > 0 || item.todo_open > 0 || item.todo_done > 0}
          <div class="na-cmeta">
            {#if item.todo_open > 0 || item.todo_done > 0}
              <span class="t-pill">☑ {item.todo_done}/{item.todo_open + item.todo_done}</span>
            {/if}
            {#each item.tags.slice(0, 3) as tg}
              <span class="t-pill">{tg}</span>
            {/each}
          </div>
        {/if}
      </div>
    {:else}
      <div class="wb-empty" data-wb-empty="notes-list">
        {hasFilter
          ? wbPick(lang, '没有匹配的备忘录，按 Esc 清空筛选。', 'No matching notes — press Esc to clear filters.')
          : wbPick(lang, '还没有备忘录，按 Ctrl+N 新建第一篇。', 'No notes yet — press Ctrl+N to create one.')}
      </div>
    {/each}
  </div>
</section>

<style>
  .na-list { width: 266px; flex-shrink: 0; border-right: 1px solid var(--border); background: var(--canvas); display: flex; flex-direction: column; min-height: 0; }
  .na-scroll { flex: 1; overflow-y: auto; padding: 8px; display: flex; flex-direction: column; gap: 6px; }
  .na-card { background: var(--surface); border: 1px solid var(--border); border-radius: 9px; padding: 9px 10px; cursor: pointer; transition: border-color 0.12s ease; }
  .na-card:hover { border-color: var(--border-strong); }
  .na-card.is-sel { border-color: var(--accent); box-shadow: 0 0 0 2px var(--ring); }
  .na-ctop { display: flex; align-items: center; justify-content: space-between; gap: 6px; margin-bottom: 4px; }
  .na-ctitle { display: inline-flex; align-items: center; gap: 4px; font-size: 13px; font-weight: 600; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .na-ctitle :global(.na-pin) { color: var(--warn); flex-shrink: 0; }
  .na-cts { font-size: 11px; color: var(--muted); flex-shrink: 0; font-variant-numeric: tabular-nums; }
  .na-csnip { font-size: 12px; color: var(--text-secondary); line-height: 1.45; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; word-break: break-word; }
  .na-cmeta { margin-top: 6px; display: flex; gap: 4px; flex-wrap: wrap; }
</style>
