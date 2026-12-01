<script lang="ts">
  import Icon from './Icon.svelte';

  interface Props {
    value?: string;
    type?: 'text' | 'password' | 'url' | 'search';
    placeholder?: string;
    maxlength?: number;
    disabled?: boolean;
    readonly?: boolean;
    invalid?: boolean;
    mono?: boolean;
    size?: 'sm' | 'md';
    id?: string;
    inputEl?: HTMLInputElement;
    autocomplete?: string;
    class?: string;
    oninput?: (val: string) => void;
    onchange?: (val: string) => void;
    onfocus?: (e: FocusEvent) => void;
    onblur?: (e: FocusEvent) => void;
    onkeydown?: (e: KeyboardEvent) => void;
  }

  let {
    value = $bindable(''),
    type = 'text',
    placeholder = '',
    maxlength = undefined,
    disabled = false,
    readonly = false,
    invalid = false,
    mono = false,
    size = 'md',
    id = undefined,
    inputEl = $bindable(),
    autocomplete = 'off',
    class: extraClass = '',
    oninput,
    onchange,
    onfocus,
    onblur,
    onkeydown,
  }: Props = $props();

  let revealed = $state(false);
  let effectiveType = $derived(type === 'password' && revealed ? 'text' : type === 'search' ? 'text' : type);

  function handleInput(e: Event) {
    const v = (e.currentTarget as HTMLInputElement).value;
    value = v;
    oninput?.(v);
  }

  function handleChange(e: Event) {
    const v = (e.currentTarget as HTMLInputElement).value;
    value = v;
    onchange?.(v);
  }

  function clearSearch() {
    value = '';
    oninput?.('');
    onchange?.('');
  }
</script>

<div class="t-input-wrap t-input-{size} {invalid ? 'is-invalid' : ''} {disabled ? 'is-disabled' : ''} {extraClass}">
  {#if type === 'search'}
    <span class="t-input-lead"><Icon name="Search" size={14} /></span>
  {/if}
  <input
    bind:this={inputEl}
    {id}
    type={effectiveType}
    {value}
    {placeholder}
    {maxlength}
    {disabled}
    {readonly}
    autocomplete={autocomplete as AutoFill}
    spellcheck="false"
    class="t-input-el {mono ? 'is-mono' : ''}"
    oninput={handleInput}
    onchange={handleChange}
    {onfocus}
    {onblur}
    {onkeydown}
  />
  {#if type === 'password'}
    <button
      type="button"
      class="t-input-act"
      tabindex="-1"
      title={revealed ? '隐藏' : '显示'}
      onclick={() => (revealed = !revealed)}
    >
      {#if revealed}<Icon name="EyeOff" size={14} />{:else}<Icon name="Eye" size={14} />{/if}
    </button>
  {:else if type === 'search' && value}
    <button type="button" class="t-input-act" tabindex="-1" title="清空" onclick={clearSearch}>
      <Icon name="X" size={13} />
    </button>
  {/if}
</div>

