<script lang="ts">
  import type { Snippet } from 'svelte';
  import Slider from '../../lib/ui/Slider.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  interface Props {
    label: string;
    desc?: string;
    checked?: boolean;
    ontoggle?: (v: boolean) => void;
    slider?: [number, number, number, number?];
    format?: (v: number) => string;
    onslide?: (v: number) => void;
    children?: Snippet;
  }

  let { label, desc = '', checked, ontoggle, slider, format, onslide, children }: Props = $props();
</script>

<div class="t-row">
  <div style="min-width:0">
    <div class="t-label">{label}</div>
    {#if desc}<div class="t-desc">{desc}</div>{/if}
  </div>
  {#if ontoggle !== undefined && checked !== undefined}
    <Switch {checked} onchange={ontoggle} />
  {:else if slider && onslide}
    <Slider value={slider[0]} min={slider[1]} max={slider[2]} step={slider[3] ?? 1} {format} oninput={onslide} />
  {:else}
    {@render children?.()}
  {/if}
</div>
