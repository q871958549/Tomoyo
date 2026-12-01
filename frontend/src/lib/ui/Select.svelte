<script lang="ts">
  import Icon from './Icon.svelte';
  import type { SelectOption } from '../types';

  interface Props {
    value?: string;
    options: SelectOption[];
    placeholder?: string;
    size?: 'sm' | 'md';
    disabled?: boolean;
    searchable?: boolean;
    align?: 'left' | 'right';
    minWidth?: string;
    class?: string;
    onchange?: (val: string) => void;
  }

  let {
    value = $bindable(''),
    options,
    placeholder = '请选择…',
    size = 'md',
    disabled = false,
    searchable = false,
    align = 'left',
    minWidth = '128px',
    class: extraClass = '',
    onchange,
  }: Props = $props();

  let open = $state(false);
  let activeIdx = $state(-1);
  let filterQ = $state('');
  let rootEl: HTMLDivElement | undefined = $state();

  let filteredOpts = $derived.by(() => {
    const q = searchable ? filterQ.trim().toLowerCase() : '';
    return q ? options.filter((o) => o.label.toLowerCase().includes(q) || (o.hint || '').toLowerCase().includes(q)) : options;
  });

  let selectedLabel = $derived(
    options.find((o) => o.value === value)?.label ?? placeholder
  );

  function toggleOpen() {
    if (disabled) return;
    open = !open;
    if (open) {
      filterQ = '';
      const idx = filteredOpts.findIndex((o) => o.value === value);
      activeIdx = idx >= 0 ? idx : 0;
    }
  }

  function pick(val: string) {
    value = val;
    open = false;
    filterQ = '';
    onchange?.(val);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (!open) {
      if (e.key === 'ArrowDown' || e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        toggleOpen();
      }
      return;
    }
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      open = false;
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      activeIdx = (activeIdx + 1) % Math.max(1, filteredOpts.length);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      activeIdx = activeIdx <= 0 ? filteredOpts.length - 1 : activeIdx - 1;
    } else if (e.key === 'Enter' && filteredOpts[activeIdx]) {
      e.preventDefault();
      pick(filteredOpts[activeIdx].value);
    }
  }

  function onWinMouseDown(e: MouseEvent) {
    if (open && rootEl && !rootEl.contains(e.target as Node)) {
      open = false;
    }
  }
</script>

<svelte:window onmousedown={onWinMouseDown} />

<div bind:this={rootEl} class="t-select-root {extraClass}" style:min-width={minWidth}>
  <button
    type="button"
    {disabled}
    aria-haspopup="listbox"
    aria-expanded={open}
    class="t-select-trigger t-select-{size} {open ? 'is-open' : ''}"
    onclick={toggleOpen}
    onkeydown={handleKeydown}
  >
    <span class="t-select-val {!options.some((o) => o.value === value) ? 'is-ph' : ''}">
      {selectedLabel}
    </span>
    <span class="t-select-chev {open ? 'is-open' : ''}">
      <Icon name="ChevronDown" size={14} />
    </span>
  </button>

  {#if open}
    <div class="t-select-menu {align === 'right' ? 'align-right' : ''}" role="listbox">
      {#if searchable}
        <input class="t-sel-q" type="text" placeholder="搜索…" bind:value={filterQ} onkeydown={handleKeydown} />
      {/if}
      {#each filteredOpts as opt, i}
        <button
          type="button"
          role="option"
          data-opt={opt.value}
          aria-selected={opt.value === value}
          class="t-select-opt {opt.value === value ? 'is-selected' : ''} {i === activeIdx ? 'is-focus' : ''}"
          onmouseenter={() => (activeIdx = i)}
          onclick={() => pick(opt.value)}
        >
          <span class="t-opt-text">
            <span>{opt.label}</span>
            {#if opt.hint}<span class="t-opt-hint">{opt.hint}</span>{/if}
          </span>
          {#if opt.value === value}
            <span class="t-opt-chk"><Icon name="Check" size={14} /></span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

