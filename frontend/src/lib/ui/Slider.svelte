<script lang="ts">
  interface Props {
    value: number;
    min: number;
    max: number;
    step?: number;
    format?: (v: number) => string;
    oninput: (v: number) => void;
  }

  let {
    value,
    min,
    max,
    step = 1,
    format = (v: number) => String(v),
    oninput,
  }: Props = $props();

  let pct = $derived(max > min ? ((value - min) / (max - min)) * 100 : 0);

  function handle(e: Event) {
    const n = Number((e.currentTarget as HTMLInputElement).value);
    if (!Number.isNaN(n)) oninput(n);
  }
</script>

<div class="t-slider-wrap">
  <input
    type="range"
    {min}
    {max}
    {step}
    {value}
    style="--pct: {pct}%"
    class="t-slider"
    oninput={handle}
  />
  <span class="t-slider-val">{format(value)}</span>
</div>

