<script lang="ts">
  import { Download, Pin, Settings, SlidersHorizontal, Upload, X } from '@lucide/svelte';
  import Button from '../../lib/ui/Button.svelte';
  import { wbPick, type WorkbenchLang } from './workbenchUx';

  interface Props {
    lang: WorkbenchLang;
    itemCount: number;
    total: number;
    hasFilters: boolean;
    captureEnabled: boolean;
    manageOpen: boolean;
    clearArmed: boolean;
    topmostActive: boolean;
    importOpen: boolean;
    importJson: string;
    onToggleManage: () => void;
    onExportBackup: () => void;
    onOpenImport: () => void;
    onClearUnpinned: () => void;
    onOpenSettings: () => void;
    onToggleTopmost: () => void;
    onClose: () => void;
    onCloseImport: () => void;
    onConfirmImport: () => void;
  }

  let {
    lang, itemCount, total, hasFilters, captureEnabled, manageOpen, clearArmed, topmostActive,
    importOpen, importJson = $bindable(),
    onToggleManage, onExportBackup, onOpenImport, onClearUnpinned,
    onOpenSettings, onToggleTopmost, onClose, onCloseImport, onConfirmImport,
  }: Props = $props();
</script>

<header class="wb-head">
  <div class="cb-head-l">
    <strong>{wbPick(lang, '剪贴板工作台', 'Clipboard Workbench')}</strong>
    <span class="t-pill">{itemCount}{hasFilters ? ` / ${total}` : ''} {wbPick(lang, '条', 'items')}</span>
    <span class="t-pill" style:color={captureEnabled ? 'var(--ok)' : 'var(--warn)'}>
      {captureEnabled ? wbPick(lang, '采集中', 'Capturing') : wbPick(lang, '已暂停', 'Paused')}
    </span>
  </div>
  <div class="cb-head-r">
    <Button variant="ghost" size="sm" active={manageOpen} onclick={onToggleManage}>
      <SlidersHorizontal size={13} />{wbPick(lang, '备份与清理', 'Manage')}
    </Button>
    {#if manageOpen}
      <div class="cb-manage-strip" data-cb-manage>
        <Button variant="secondary" size="sm" onclick={onExportBackup}><Download size={13} />{wbPick(lang, '导出 JSON', 'Export JSON')}</Button>
        <Button variant="secondary" size="sm" onclick={onOpenImport}><Upload size={13} />{wbPick(lang, '导入', 'Import')}</Button>
        <Button variant="danger" size="sm" onclick={onClearUnpinned}>{clearArmed ? wbPick(lang, '确认清空', 'Confirm') : wbPick(lang, '清空非置顶', 'Clear unpinned')}</Button>
      </div>
    {/if}
    <Button variant="icon" size="sm" title={wbPick(lang, '剪贴板插件设置', 'Clipboard settings')} onclick={onOpenSettings}><Settings size={14} /></Button>
    <Button variant="icon" size="sm" active={topmostActive} title={wbPick(lang, '置顶 (Ctrl+Shift+T)', 'Pin on top (Ctrl+Shift+T)')} onclick={onToggleTopmost}><Pin size={14} /></Button>
    <Button variant="icon" size="sm" title={wbPick(lang, '关闭', 'Close')} onclick={onClose}><X size={14} /></Button>
  </div>
</header>

{#if importOpen}
  <div class="modal-bg">
    <div class="t-card modal-box">
      <div class="det-head">
        <strong>{wbPick(lang, '导入 JSON 剪贴板备份', 'Import JSON Clipboard Backup')}</strong>
        <Button variant="icon" size="sm" onclick={onCloseImport}><X size={14} /></Button>
      </div>
      <textarea class="modal-ta" bind:value={importJson} placeholder={wbPick(lang, '粘贴导出的 JSON 数组…', 'Paste exported JSON array…')}></textarea>
      <div class="modal-acts">
        <Button variant="secondary" size="sm" onclick={onCloseImport}>{wbPick(lang, '取消', 'Cancel')}</Button>
        <Button variant="primary" size="sm" onclick={onConfirmImport}>{wbPick(lang, '确认导入', 'Import')}</Button>
      </div>
    </div>
  </div>
{/if}

<style>
  .cb-head-l, .cb-head-r, .cb-manage-strip { display: flex; align-items: center; gap: 7px; flex-wrap: wrap; }
  .cb-manage-strip { padding-right: 6px; border-right: 1px solid var(--border); }
  .det-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding-bottom: 10px; border-bottom: 1px solid var(--border); }
  .modal-bg { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.45); display: grid; place-items: center; z-index: 90; }
  .modal-box { width: 520px; max-width: 92vw; padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
  .modal-ta {
    width: 100%; height: 180px; border: 1px solid var(--border); border-radius: 8px; padding: 10px;
    background: var(--canvas); color: var(--text); font-family: var(--font-mono); font-size: 12px; outline: none;
  }
  .modal-acts { display: flex; justify-content: flex-end; gap: 8px; }
</style>
