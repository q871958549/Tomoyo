<script lang="ts">
  import type { Lang } from '../../lib/i18n';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import { formatSearchHitPath, searchSettingsEntries, type SettingSearchEntry } from '../../lib/settings_search';
  import Input from '../../lib/ui/Input.svelte';

  let { st, lang, onPick }: {
    st: SettingsRuntimeState; lang: Lang; onPick: (hit: SettingSearchEntry) => void;
  } = $props();
  let query = $state('');
  let index = $state(0);
  let input = $state<HTMLInputElement>();
  const hits = $derived(searchSettingsEntries(query, 8, st));
  const t = (zh: string, en: string) => lang === 'en' ? en : zh;

  $effect(() => {
    if (!input) return;
    input.setAttribute('role', 'combobox');
    input.setAttribute('aria-autocomplete', 'list');
    input.setAttribute('aria-label', t('搜索设置', 'Search settings'));
    input.setAttribute('aria-expanded', String(!!query.trim()));
    if (query.trim()) input.setAttribute('aria-controls', 'setting-hits');
    else input.removeAttribute('aria-controls');
    if (hits[index]) input.setAttribute('aria-activedescendant', 'hit-' + index);
    else input.removeAttribute('aria-activedescendant');
  });

  export function focus() {
    input?.focus();
    input?.select();
  }

  export function dismiss() {
    if (!query) return false;
    query = '';
    index = 0;
    return true;
  }

  function pick(hit: SettingSearchEntry) {
    dismiss();
    onPick(hit);
  }

  function navigate(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && hits.length) {
      e.preventDefault();
      index = (index + (e.key === 'ArrowDown' ? 1 : -1) + hits.length) % hits.length;
      document.getElementById('hit-' + index)?.scrollIntoView?.({ block: 'nearest' });
    } else if (e.key === 'Enter' && hits.length) {
      e.preventDefault();
      pick(hits[index] ?? hits[0]);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      if (!dismiss()) input?.blur();
    } else if (e.key === 'Tab') dismiss();
  }
</script>

<svelte:window onmousedown={(e) => { if (query && !(e.target as Element)?.closest?.('[data-settings-search]')) dismiss(); }} />
<div class="side-search" data-settings-search>
  <Input bind:inputEl={input} bind:value={query} type="search" size="sm" maxlength={120}
    placeholder={t('搜索设置或快捷键（/ 或 Ctrl+F）', 'Search settings or shortcuts (/ or Ctrl+F)')}
    oninput={() => (index = 0)} onkeydown={navigate} />
  {#if query.trim()}
    <div class="hit-pop" id="setting-hits" role="listbox" aria-label={t('设置结果', 'Matching settings')}>
      {#each hits as hit, idx (hit.id)}
        <button id={'hit-' + idx} role="option" tabindex="-1" aria-selected={idx === index} data-search-hit={hit.id}
          class="hit-item" class:is-sel={idx === index} onmousemove={() => (index = idx)} onclick={() => pick(hit)}>
          <span class="hit-title">{t(hit.zh, hit.en)}</span>
          {#if hit.spec !== undefined}<kbd class="t-kbd">{hit.spec || t('未绑定', 'Unbound')}</kbd>{/if}
          {#if hit.disabled}<span class="t-pill">{t('已停用', 'Off')}</span>{/if}
          <span class="t-pill">{formatSearchHitPath(hit, lang)}</span>
        </button>
      {:else}
        <div class="t-desc" style="padding:8px 10px">{t('未找到设置，试试「截图快捷键」或「远控」', 'No matches. Try “screenshot shortcut” or “remote”.')}</div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .side-search { margin-bottom: 14px; }
  .hit-pop { max-height: min(350px, 50vh); overflow-y: auto; }
  .hit-item { display: flex; align-items: center; gap: 8px; flex-shrink: 0; min-height: 32px; flex-wrap: wrap; }
  .hit-item.is-sel { background: var(--accent-soft); color: var(--accent); }
  .hit-title { flex: 1 1 110px; min-width: 0; overflow-wrap: anywhere; }
  .hit-item .t-pill { max-width: 45%; overflow: hidden; text-overflow: ellipsis; }
  .hit-item kbd { white-space: normal; overflow-wrap: anywhere; }
</style>
