<script lang="ts">
  interface Option {
    value: string;
    label: string;
  }
  interface Props {
    value: string;
    options: Option[];
    onchange: (val: string) => void;
  }

  let { value, options, onchange }: Props = $props();
</script>

<div class="t-seg" role="tablist">
  {#each options as opt}
    <button
      type="button"
      role="tab"
      aria-selected={value === opt.value}
      class="t-seg-btn {value === opt.value ? 'is-active' : ''}"
      onclick={() => onchange(opt.value)}
    >
      {opt.label}
    </button>
  {/each}
</div>

