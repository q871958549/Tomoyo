<script module lang="ts">
  export interface WordItem {
    word: string;
    translation: string;
    phonetic?: string;
    note?: string;
  }
  export interface HistItem {
    source: string;
    translated: string;
    engine: string;
    target_lang: string;
  }
</script>

<script lang="ts">
  import { X } from '@lucide/svelte';
  import Button from '../../lib/ui/Button.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import { wbPick, type WorkbenchLang } from '../clipboard/workbenchUx';

  interface Props {
    lang?: WorkbenchLang;
    mode: 'wordbook' | 'history';
    wordbook: WordItem[];
    history: HistItem[];
    query?: string;
    clearArmed: boolean;
    activeIdx?: number;
    onClearHistory: () => void;
    onDeleteWord: (word: string) => void;
    onLoadEntry: (text: string, targetLang: string) => void;
    onClose: () => void;
  }

  let {
    lang = 'zh',
    mode,
    wordbook,
    history,
    query = $bindable(''),
    clearArmed,
    activeIdx = 0,
    onClearHistory,
    onDeleteWord,
    onLoadEntry,
    onClose,
  }: Props = $props();

  let filteredWords = $derived(
    wordbook.filter((w) => {
      const q = query.trim().toLowerCase();
      return !q || w.word.toLowerCase().includes(q) || w.translation.toLowerCase().includes(q);
    }),
  );
  let filteredHist = $derived(
    history.filter((h) => {
      const q = query.trim().toLowerCase();
      return !q || h.source.toLowerCase().includes(q) || h.translated.toLowerCase().includes(q);
    }),
  );
</script>

<aside class="drawer">
  <div class="drawer-head">
    <strong>
      {mode === 'wordbook'
        ? `${wbPick(lang, '生词本', 'Wordbook')} (${wordbook.length})`
        : `${wbPick(lang, '历史', 'History')} (${history.length})`}
    </strong>
    <div class="drawer-acts">
      {#if mode === 'history' && history.length > 0}
        <Button variant="danger" size="sm" onclick={onClearHistory}>
          {clearArmed ? wbPick(lang, '确认清空', 'Confirm') : wbPick(lang, '清空', 'Clear')}
        </Button>
      {/if}
      <Button variant="icon" size="sm" title={wbPick(lang, '收起侧栏 (Esc)', 'Close drawer (Esc)')} onclick={onClose}>
        <X size={14} />
      </Button>
    </div>
  </div>
  <div class="drawer-q">
    <Input type="search" size="sm" bind:value={query} placeholder={wbPick(lang, '筛选词条…', 'Filter entries…')} />
  </div>
  <div class="drawer-list">
    {#if mode === 'wordbook'}
      {#each filteredWords as w, i}
        <div
          role="button"
          tabindex="0"
          aria-label={`${wbPick(lang, '载入生词', 'Load word')} ${w.word}`}
          class="d-card"
          class:is-active={i === activeIdx}
          onclick={() => onLoadEntry(w.word, 'auto')}
          onkeydown={(e) => { if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); onLoadEntry(w.word, 'auto'); } }}
        >
          <div class="d-src">{w.word} {#if w.phonetic}<span class="phonetic">{w.phonetic}</span>{/if}</div>
          <div class="d-tr">{w.translation}</div>
          <div class="d-foot">
            <span>{w.note || wbPick(lang, '生词', 'Saved')}</span>
            <Button variant="danger" size="sm" onclick={(e) => { e.stopPropagation(); onDeleteWord(w.word); }}>
              {wbPick(lang, '移除', 'Remove')}
            </Button>
          </div>
        </div>
      {:else}
        <div class="empty-tip">
          {query.trim()
            ? wbPick(lang, '没有匹配的收藏词条', 'No matching saved words')
            : wbPick(lang, '点击译文星标即可收藏常用词句', 'Star any translation to save words here')}
        </div>
      {/each}
    {:else}
      {#each filteredHist as h, i}
        <div
          role="button"
          tabindex="0"
          aria-label={`${wbPick(lang, '载入历史', 'Load history')} ${h.source}`}
          class="d-card"
          class:is-active={i === activeIdx}
          onclick={() => onLoadEntry(h.source, h.target_lang || 'auto')}
          onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onLoadEntry(h.source, h.target_lang || 'auto'); } }}
        >
          <div class="d-src">{h.source}</div>
          <div class="d-tr">{h.translated}</div>
          <div class="d-foot"><span>{h.engine} · → {h.target_lang}</span></div>
        </div>
      {:else}
        <div class="empty-tip">
          {query.trim()
            ? wbPick(lang, '没有匹配的历史记录', 'No matching history entries')
            : wbPick(lang, '翻译过的词句会自动留存在这里', 'Recent translations appear here automatically')}
        </div>
      {/each}
    {/if}
  </div>
</aside>

<style>
  .drawer {
    width: 276px; flex-shrink: 0; border-left: 1px solid var(--border); background: var(--sidebar);
    display: flex; flex-direction: column; min-height: 0;
  }
  .drawer-head { padding: 10px 12px; border-bottom: 1px solid var(--border); display: flex; align-items: center; justify-content: space-between; font-size: 13px; }
  .drawer-acts { display: flex; align-items: center; gap: 6px; }
  .drawer-q { padding: 8px 10px; border-bottom: 1px solid var(--border); }
  .drawer-list { flex: 1; overflow-y: auto; padding: 8px; display: flex; flex-direction: column; gap: 6px; }
  .d-card {
    background: var(--surface); border: 1px solid var(--border); border-radius: 8px;
    padding: 8px 10px; cursor: pointer; transition: border-color 0.12s ease;
  }
  .d-card:hover, .d-card.is-active { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 8%, var(--surface)); }
  .d-src { font-weight: 500; font-size: 12.5px; word-break: break-word; }
  .d-tr { font-size: 12px; color: var(--muted); margin-top: 3px; word-break: break-word; }
  .d-foot { display: flex; align-items: center; justify-content: space-between; margin-top: 5px; font-size: 11px; color: var(--muted); }
  .phonetic { color: var(--accent); font-weight: 500; font-family: "Cascadia Mono", Consolas, monospace; font-size: 12px; }
  .empty-tip { text-align: center; padding: 28px 10px; font-size: 12px; color: var(--muted); line-height: 1.5; }
</style>
