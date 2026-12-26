<script lang="ts">
  import { ICON_NODES, type IconName } from './iconNodes';
  let { name, size = 13, class: cls = '' }: { name: IconName; size?: number; class?: string } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="lucide {cls}"><path d={ICON_NODES[name] || ''} /></svg>
