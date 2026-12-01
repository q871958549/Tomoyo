<script lang="ts">
  import Icon from './Icon.svelte';

  interface Props {
    selected: string[];
    suggestions: string[];
    placeholder?: string;
    emptyText?: string;
    normalize?: (raw: string) => string | null;
    invalidMessage?: string;
    onchange: (next: string[]) => void;
  }

  let {
    selected,
    suggestions,
    placeholder = '搜索或输入…',
    emptyText = '暂无条目',
    normalize = (s: string) => s.trim() || null,
    invalidMessage = '格式无效',
    onchange,
  }: Props = $props();

  let query = $state('');
  let open = $state(false);
  let activeIdx = $state(0);
  let errMsg = $state('');
  let rootEl: HTMLDivElement | undefined = $state();

  let selectedLower = $derived(new Set(selected.map((s) => s.toLowerCase())));

  let candidates = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const list = suggestions
      .filter((s) => !selectedLower.has(s.toLowerCase()) && (!q || s.toLowerCase().includes(q)))
      .slice(0, 12)
      .map((v) => ({ value: v, isCustom: false }));
    const custom = q ? normalize(q) : null;
    if (custom && !selectedLower.has(custom.toLowerCase()) && !list.some((x) => x.value.toLowerCase() === custom.toLowerCase())) {
      list.push({ value: custom, isCustom: true });
    }
    return list;
  });

  function addItem(raw: string) {
    const norm = normalize(raw);
    if (!norm) {
      errMsg = invalidMessage;
      return;
    }
    errMsg = '';
    if (!selectedLower.has(norm.toLowerCase()) && selected.length < 32) {
      onchange([...selected, norm]);
    }
    query = '';
    open = false;
  }

  function removeItem(idx: number) {
    const next = selected.slice();
    next.splice(idx, 1);
    onchange(next);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      open = false;
      return;
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      open = true;
      activeIdx = candidates.length ? (activeIdx + 1) % candidates.length : 0;
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      activeIdx = candidates.length ? (activeIdx <= 0 ? candidates.length - 1 : activeIdx - 1) : 0;
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (open && candidates[activeIdx]) {
        addItem(candidates[activeIdx].value);
      } else if (query.trim()) {
        addItem(query);
      }
    }
  }

  function onWinMouseDown(e: MouseEvent) {
    if (open && rootEl && !rootEl.contains(e.target as Node)) {
      open = false;
    }
  }
</script>

<svelte:window onmousedown={onWinMouseDown} />

<div bind:this={rootEl} class="t-combo-root">
  <div class="t-combo-input-box {errMsg ? 'is-err' : ''}">
    <span class="t-combo-ico"><Icon name="Search" size={14} /></span>
    <input
      type="text"
      bind:value={query}
      {placeholder}
      maxlength={48}
      autocomplete="off"
      spellcheck="false"
      class="t-combo-input"
      onfocus={() => { open = true; activeIdx = 0; }}
      oninput={() => { open = true; activeIdx = 0; errMsg = ''; }}
      onkeydown={handleKeydown}
    />
    {#if query}
      <button type="button" class="t-combo-clr" tabindex="-1" onclick={() => { query = ''; errMsg = ''; }}>
        <Icon name="X" size={13} />
      </button>
    {/if}
  </div>

  {#if open && candidates.length > 0}
    <div class="t-combo-menu" role="listbox">
      {#each candidates as c, i}
        <button
          type="button"
          role="option"
          aria-selected={i === activeIdx}
          class="t-combo-opt {i === activeIdx ? 'is-focus' : ''}"
          onmouseenter={() => (activeIdx = i)}
          onmousedown={(e) => { e.preventDefault(); addItem(c.value); }}
        >
          {#if c.isCustom}
            <Icon name="Plus" size={13} />
            <span>添加 {c.value}</span>
          {:else}
            <span>{c.value}</span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}

  {#if errMsg}
    <div class="t-combo-err">{errMsg}</div>
  {/if}

  <div class="t-combo-tags">
    {#if selected.length === 0}
      <span class="t-desc">{emptyText}</span>
    {:else}
      {#each selected as item, idx}
        <span class="t-tag">
          <span>{item}</span>
          <button type="button" class="t-tag-x" title="移除" onclick={() => removeItem(idx)}>
            <Icon name="X" size={11} />
          </button>
        </span>
      {/each}
    {/if}
  </div>
</div>

