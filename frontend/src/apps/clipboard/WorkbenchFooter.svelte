<script lang="ts">
  import type { ShortcutHint, WorkbenchId } from './workbenchUx';

  interface Props {
    workbench: WorkbenchId;
    toast: string;
    toastError?: boolean;
    hints: ShortcutHint[];
    extraActionLabel?: string;
    onExtraAction?: () => void;
  }

  let {
    workbench,
    toast,
    toastError = false,
    hints,
    extraActionLabel = '',
    onExtraAction,
  }: Props = $props();
</script>

<footer class="wb-foot" data-wb-footer={workbench}>
  <span class="wb-foot-toast" class:is-err={toastError} title={toast}>{toast}</span>
  <div class="wb-foot-r">
    {#if extraActionLabel && onExtraAction}
      <button type="button" class="wb-foot-link" onclick={onExtraAction}>{extraActionLabel}</button>
    {/if}
    <div class="wb-shortcuts" data-wb-shortcuts>
      {#each hints.slice(0, 4) as h (h.id)}
        <span class="wb-hint" data-shortcut-id={h.id}>
          <kbd class="wb-kbd">{h.keys}</kbd>
          <span>{h.label}</span>
        </span>
      {/each}
    </div>
  </div>
</footer>

<style>
  .wb-foot { gap: 12px; }
  .wb-foot-toast {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .wb-foot-toast.is-err { color: var(--danger); }
  .wb-foot-r {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }
  .wb-shortcuts {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }
  .wb-hint {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
  }
  .wb-kbd {
    display: inline-flex;
    align-items: center;
    height: 18px;
    padding: 0 5px;
    border-radius: 4px;
    border: 1px solid var(--border-strong);
    background: var(--canvas);
    color: var(--text-secondary);
    font-family: var(--font-mono);
    font-size: 10.5px;
    line-height: 1;
  }
  .wb-foot-link {
    border: 0;
    background: transparent;
    color: var(--accent);
    cursor: pointer;
    font-size: 11.5px;
    text-decoration: underline;
    white-space: nowrap;
  }
</style>
