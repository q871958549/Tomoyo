<script lang="ts">
  import { Copy, Trash2, Volume2 } from '@lucide/svelte';
  import Button from '../../lib/ui/Button.svelte';
  import { wbPick, type WorkbenchLang } from '../clipboard/workbenchUx';

  interface Props {
    lang: WorkbenchLang;
    sourceText: string;
    srcEl?: HTMLTextAreaElement;
    onInput: () => void;
    onSpeak: () => void;
    onCopy: () => void;
    onClear: () => void;
    onContextMenu: (e: MouseEvent) => void;
  }

  let {
    lang,
    sourceText = $bindable(),
    srcEl = $bindable(),
    onInput,
    onSpeak,
    onCopy,
    onClear,
    onContextMenu,
  }: Props = $props();
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="t-card src-card" oncontextmenu={onContextMenu}>
  <textarea
    bind:this={srcEl}
    bind:value={sourceText}
    spellcheck="false"
    placeholder={wbPick(lang, '输入或粘贴文本，自动并行对照翻译…', 'Type or paste text to translate across engines…')}
    oninput={onInput}
  ></textarea>
  <div class="src-foot">
    <span class="t-pill">{sourceText.length} {wbPick(lang, '字', 'chars')}</span>
    <div class="src-acts">
      <Button variant="icon" size="sm" title={wbPick(lang, '朗读原文', 'Read aloud')} disabled={!sourceText.trim()} onclick={onSpeak}>
        <Volume2 size={14} />
      </Button>
      <Button variant="icon" size="sm" title={wbPick(lang, '复制原文', 'Copy source')} disabled={!sourceText.trim()} onclick={onCopy}>
        <Copy size={14} />
      </Button>
      <Button variant="icon" size="sm" title={wbPick(lang, '清空', 'Clear')} disabled={!sourceText} onclick={onClear}>
        <Trash2 size={14} />
      </Button>
    </div>
  </div>
</div>

<style>
  .src-card { padding: 12px 14px 10px; }
  .src-card textarea {
    width: 100%; min-height: 92px; max-height: 200px; border: 0; outline: none; resize: vertical;
    background: transparent; color: var(--text); font-family: inherit; font-size: 14px; line-height: 1.65;
  }
  .src-foot {
    display: flex; align-items: center; justify-content: space-between;
    margin-top: 6px; padding-top: 8px; border-top: 1px solid var(--border);
  }
  .src-acts { display: flex; align-items: center; gap: 6px; }
</style>
