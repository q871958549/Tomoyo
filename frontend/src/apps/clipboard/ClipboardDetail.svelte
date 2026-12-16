<script lang="ts">
  import { Copy, ExternalLink, Languages, Save, Star, Trash2, WrapText } from '@lucide/svelte';
  import { postHost } from '../../lib/ipc';
  import Button from '../../lib/ui/Button.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import type { ClipItem } from './clipTypes';

  interface Props {
    current: ClipItem | null;
    draftText: string;
    draftTag: string;
    draftNote: string;
    deleteArmed: boolean;
    previewCache: Record<string, string>;
    fmtTime: (ts: number) => string;
    onCopy: (item: ClipItem, singleLine: boolean) => void;
    onTranslate: (item: ClipItem) => void;
    onTogglePin: (key: string) => void;
    onDelete: (key: string) => void;
    onSave: () => void;
  }

  let {
    current, draftText = $bindable(), draftTag = $bindable(), draftNote = $bindable(),
    deleteArmed, previewCache, fmtTime, onCopy, onTranslate, onTogglePin, onDelete, onSave,
  }: Props = $props();
</script>

<section class="cb-detail">
  {#if !current}
    <div class="wb-empty" style="margin:auto">选择左侧条目查看或编辑详情</div>
  {:else}
    <div class="det-head">
      <div class="cb-head-l">
        <span class="t-pill">{current.subtype.toUpperCase()}</span>
        <span class="t-desc">{current.source_app || '未知来源'} · {fmtTime(current.ts)}</span>
      </div>
      <div class="cb-head-r">
        <Button variant="primary" size="sm" onclick={() => onCopy(current, false)}><Copy size={13} />复制</Button>
        {#if current.kind !== 'image'}
          <Button variant="secondary" size="sm" onclick={() => onCopy(current, true)}><WrapText size={13} />单行</Button>
        {/if}
        {#if current.kind === 'text'}
          <Button variant="secondary" size="sm" onclick={() => onTranslate(current)}><Languages size={13} />翻译</Button>
        {/if}
        <Button variant="secondary" size="sm" active={current.pinned} onclick={() => onTogglePin(current.key)}>
          <Star size={13} />{current.pinned ? '取消置顶' : '置顶'}
        </Button>
        <Button variant="danger" size="sm" onclick={() => onDelete(current.key)} title="删除记录">
          <Trash2 size={13} />{#if deleteArmed}确认{/if}
        </Button>
      </div>
    </div>
    <div class="det-meta">
      <Input size="sm" bind:value={draftTag} placeholder="标签（如 work / api）" maxlength={24} />
      <Input size="sm" bind:value={draftNote} placeholder="备注说明…" maxlength={120} />
      <Button variant="secondary" size="sm" onclick={onSave}><Save size={13} />保存</Button>
    </div>
    {#if current.kind === 'image'}
      <div class="img-stage"><img src={current.image_url || previewCache[current.key] || ''} alt="Preview" /></div>
      <div class="img-bar">
        <Button variant="secondary" size="sm" onclick={() => current.image_path && postHost({ cmd: 'open_path', path: current.image_path })}>
          <ExternalLink size={13} />打开原图文件
        </Button>
      </div>
    {:else}
      <textarea class="det-ta" bind:value={draftText} readonly={current.kind === 'files'} spellcheck="false"></textarea>
    {/if}
  {/if}
</section>

<style>
  .cb-head-l, .cb-head-r { display: flex; align-items: center; gap: 7px; }
  .cb-detail { flex: 1; display: flex; flex-direction: column; min-width: 0; background: var(--surface); }
  .det-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--border); flex-wrap: wrap; }
  .det-meta { display: grid; grid-template-columns: 150px 1fr auto; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--border); background: var(--canvas); }
  .det-ta {
    flex: 1; width: 100%; border: 0; outline: none; resize: none; padding: 14px; background: transparent;
    color: var(--text); font-family: var(--font-mono); font-size: 13px; line-height: 1.65;
  }
  .img-stage { flex: 1; display: grid; place-items: center; overflow: auto; padding: 16px; background: var(--img-stage); }
  .img-stage img { max-width: 100%; max-height: 100%; border-radius: 8px; box-shadow: var(--shadow-pop); }
  .img-bar { padding: 10px 14px; border-top: 1px solid var(--border); display: flex; justify-content: flex-end; }
</style>
