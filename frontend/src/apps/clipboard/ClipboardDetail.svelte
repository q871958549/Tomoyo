<script lang="ts">
  import { Copy, ExternalLink, FolderOpen, Hash, Languages, Pin, Save, Star, Trash2, WrapText } from '@lucide/svelte';
  import { postHost } from '../../lib/ipc';
  import Button from '../../lib/ui/Button.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import type { ClipItem } from './clipTypes';
  import { wbPick, type WorkbenchLang } from './workbenchUx';

  interface Props {
    lang?: WorkbenchLang;
    current: ClipItem | null;
    draftText: string;
    draftTag: string;
    draftNote: string;
    deleteArmed: boolean;
    previewCache: Record<string, string>;
    fmtTime: (ts: number) => string;
    onCopy: (item: ClipItem, singleLine: boolean) => void;
    onPaste?: (item: ClipItem) => void;
    onTranslate: (item: ClipItem) => void;
    onPinDesktop: (item: ClipItem) => void;
    onTogglePin: (key: string) => void;
    onDelete: (key: string) => void;
    onSave: () => void;
  }

  let {
    lang = 'zh',
    current, draftText = $bindable(), draftTag = $bindable(), draftNote = $bindable(),
    deleteArmed, previewCache, fmtTime, onCopy, onPaste, onTranslate, onPinDesktop, onTogglePin, onDelete, onSave,
  }: Props = $props();

  let targetPath = $derived.by(() => {
    if (!current) return '';
    if (current.kind === 'files') return current.files?.[0] || '';
    if (current.subtype === 'path') return (draftText || current.text || '').trim().replace(/^"|"$/g, '');
    return '';
  });

  let metaExpanded = $state(false);
  let showMeta = $derived(
    metaExpanded || Boolean(current?.tag || current?.note || draftTag.trim() || draftNote.trim()),
  );
</script>

<section class="cb-detail">
  {#if !current}
    <div class="wb-empty" style="margin:auto" data-wb-empty="clipboard-detail">
      {wbPick(lang, '从左侧选择一条记录即可预览、编辑或复制。', 'Select an item on the left to preview, edit, or copy.')}
    </div>
  {:else}
    <div class="det-head">
      <div class="cb-head-l">
        <span class="t-pill">{current.subtype.toUpperCase()}</span>
        <span class="t-desc">{current.source_app || wbPick(lang, '未知来源', 'Unknown app')} · {fmtTime(current.ts)}</span>
        {#if !showMeta}
          <button type="button" class="meta-toggle" onclick={() => (metaExpanded = true)}>
            <Hash size={11} />{wbPick(lang, '标签与备注', 'Tag & note')}
          </button>
        {/if}
      </div>
      <div class="cb-head-r">
        <Button variant="primary" size="sm" onclick={() => onCopy(current, false)}>
          <Copy size={13} />{wbPick(lang, '复制', 'Copy')}
        </Button>
        {#if onPaste}
          <Button variant="secondary" size="sm" onclick={() => onPaste(current)} title="Ctrl+Enter">
            {wbPick(lang, '贴回', 'Paste')}
          </Button>
        {/if}
        {#if current.kind !== 'image'}
          <Button variant="secondary" size="sm" onclick={() => onCopy(current, true)}>
            <WrapText size={13} />{wbPick(lang, '单行', 'Single line')}
          </Button>
        {/if}
        {#if current.kind === 'text'}
          <Button variant="secondary" size="sm" onclick={() => onTranslate(current)}>
            <Languages size={13} />{wbPick(lang, '翻译', 'Translate')}
          </Button>
        {/if}
        {#if current.subtype === 'link'}
          <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'open_external', url: (draftText || current.text || '').trim() })}>
            <ExternalLink size={13} />{wbPick(lang, '打开链接', 'Open URL')}
          </Button>
        {/if}
        {#if targetPath}
          <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'open_path', path: targetPath })}>
            <ExternalLink size={13} />{wbPick(lang, '打开路径', 'Open')}
          </Button>
          <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'reveal_path', path: targetPath })}>
            <FolderOpen size={13} />{wbPick(lang, '定位', 'Reveal')}
          </Button>
        {/if}
        <Button variant="secondary" size="sm" onclick={() => onPinDesktop(current)}>
          <Pin size={13} />{wbPick(lang, '贴到桌面', 'Pin')}
        </Button>
        <Button variant="secondary" size="sm" active={current.pinned} onclick={() => onTogglePin(current.key)}>
          <Star size={13} />{current.pinned ? wbPick(lang, '取消置顶', 'Unpin') : wbPick(lang, '置顶', 'Pin')}
        </Button>
        <Button variant="danger" size="sm" onclick={() => onDelete(current.key)} title={wbPick(lang, '删除记录', 'Delete item')}>
          <Trash2 size={13} />{#if deleteArmed}{wbPick(lang, '确认', 'Confirm')}{/if}
        </Button>
      </div>
    </div>
    {#if showMeta}
      <div class="det-meta">
        <Input size="sm" bind:value={draftTag} placeholder={wbPick(lang, '标签（如 work / api）', 'Tag (e.g. work / api)')} maxlength={24} />
        <Input size="sm" bind:value={draftNote} placeholder={wbPick(lang, '备注说明…', 'Add a short note…')} maxlength={120} />
        <Button variant="secondary" size="sm" onclick={onSave}><Save size={13} />{wbPick(lang, '保存', 'Save')}</Button>
      </div>
    {/if}
    {#if current.kind === 'image'}
      <div class="img-stage"><img src={current.image_url || previewCache[current.key] || ''} alt="Preview" /></div>
      <div class="img-bar">
        <Button variant="secondary" size="sm" onclick={() => current.image_path && postHost({ cmd: 'open_path', path: current.image_path })}>
          <ExternalLink size={13} />{wbPick(lang, '打开原图文件', 'Open original image')}
        </Button>
      </div>
    {:else}
      <textarea class="det-ta" bind:value={draftText} readonly={current.kind === 'files'} spellcheck="false"></textarea>
    {/if}
  {/if}
</section>

<style>
  .cb-head-l, .cb-head-r { display: flex; align-items: center; gap: 7px; flex-wrap: wrap; }
  .cb-detail { flex: 1; display: flex; flex-direction: column; min-width: 0; background: var(--surface); }
  .det-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--border); flex-wrap: wrap; }
  .meta-toggle {
    display: inline-flex; align-items: center; gap: 3px; height: 22px; padding: 0 7px;
    border-radius: 99px; border: 1px dashed var(--border-strong); color: var(--muted);
    font-size: 11px; cursor: pointer;
  }
  .meta-toggle:hover { border-color: var(--accent); color: var(--accent); }
  .det-meta { display: grid; grid-template-columns: 150px 1fr auto; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--border); background: var(--canvas); }
  .det-ta {
    flex: 1; width: 100%; border: 0; outline: none; resize: none; padding: 14px; background: transparent;
    color: var(--text); font-family: var(--font-mono); font-size: 13px; line-height: 1.65;
  }
  .img-stage { flex: 1; display: grid; place-items: center; overflow: auto; padding: 16px; background: var(--img-stage); }
  .img-stage img { max-width: 100%; max-height: 100%; border-radius: 8px; box-shadow: var(--shadow-pop); }
  .img-bar { padding: 10px 14px; border-top: 1px solid var(--border); display: flex; justify-content: flex-end; }
</style>
