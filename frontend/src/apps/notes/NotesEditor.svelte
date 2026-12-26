<script lang="ts">
  import {
    Archive, ArchiveRestore, CheckSquare, Clock, Code2, Columns2, Copy, Edit3, ExternalLink,
    Eye, Heading2, Link2, Pin, Plus, RotateCcw, Send, SlidersHorizontal, Star, Trash2, X,
  } from '@lucide/svelte';
  import { postHost } from '../../lib/ipc';
  import Button from '../../lib/ui/Button.svelte';
  import { wbPick, type WorkbenchLang } from '../clipboard/workbenchUx';
  import { renderNoteMarkdown } from './markdown';
  import type { EditorViewMode, NoteItem } from './types';

  interface Props {
    lang?: WorkbenchLang;
    note: NoteItem | null;
    titleDraft: string;
    bodyDraft: string;
    tagsDraft: string[];
    dirty: boolean;
    saving: boolean;
    deleteArmed?: boolean;
    moreOpen?: boolean;
    viewMode: EditorViewMode;
    topmostActive: boolean;
    onChangeTitle: (v: string) => void;
    onChangeBody: (v: string) => void;
    onChangeTags: (tags: string[]) => void;
    onChangeView: (v: EditorViewMode) => void;
    onToggleMore: () => void;
    onSaveNow: () => void;
    onTogglePin: () => void;
    onToggleTodo: (lineIdx: number) => void;
    onArchiveOrRestore: () => void;
    onDelete: () => void;
    onOpenWikiLink: (target: string) => void;
    onSelectTag: (tag: string) => void;
    onCreateFirst: () => void;
    onOpenDaily: () => void;
    onToggleTopmost: () => void;
    onToast: (msg: string) => void;
  }

  let {
    lang = 'zh',
    note, titleDraft, bodyDraft, tagsDraft, dirty, saving,
    deleteArmed = false, moreOpen = false, viewMode, topmostActive,
    onChangeTitle, onChangeBody, onChangeTags, onChangeView, onToggleMore,
    onSaveNow, onTogglePin, onToggleTodo, onArchiveOrRestore, onDelete,
    onOpenWikiLink, onSelectTag, onCreateFirst, onOpenDaily, onToggleTopmost, onToast,
  }: Props = $props();

  let newTagInput = $state('');
  let textareaEl: HTMLTextAreaElement | undefined = $state();

  let renderedHtml = $derived(renderNoteMarkdown(bodyDraft));
  let wordCount = $derived(bodyDraft.replace(/\s+/g, '').length);
  let lineCount = $derived(bodyDraft ? bodyDraft.split('\n').length : 0);

  function addTagFromInput() {
    const raw = newTagInput.trim().replace(/^#+/, '');
    newTagInput = '';
    if (!raw) return;
    const norm = `#${raw}`;
    if (!tagsDraft.some((t) => t.toLowerCase() === norm.toLowerCase())) {
      onChangeTags([...tagsDraft, norm]);
    }
  }

  function removeTag(tag: string) {
    onChangeTags(tagsDraft.filter((t) => t !== tag));
  }

  function insertSnippet(snippet: string) {
    const el = textareaEl;
    if (!el) {
      onChangeBody(bodyDraft ? `${bodyDraft}\n${snippet}` : snippet);
      return;
    }
    const start = el.selectionStart ?? bodyDraft.length;
    const end = el.selectionEnd ?? bodyDraft.length;
    const next = `${bodyDraft.slice(0, start)}${snippet}${bodyDraft.slice(end)}`;
    onChangeBody(next);
    requestAnimationFrame(() => {
      el.focus();
      const pos = start + snippet.length;
      el.setSelectionRange(pos, pos);
    });
  }

  function handleEditorKey(e: KeyboardEvent) {
    if (e.key === 'Tab' && textareaEl) {
      e.preventDefault();
      insertSnippet('  ');
    }
  }

  function handlePreviewClick(e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (!target) return;
    const todoEl = target.closest('[data-todo-line]') as HTMLElement | null;
    if (todoEl) {
      const idx = Number(todoEl.dataset.todoLine);
      if (Number.isFinite(idx)) { e.preventDefault(); onToggleTodo(idx); }
      return;
    }
    const wikiEl = target.closest('[data-wikilink]') as HTMLElement | null;
    if (wikiEl?.dataset.wikilink) { e.preventDefault(); onOpenWikiLink(wikiEl.dataset.wikilink); return; }
    const tagEl = target.closest('[data-tag]') as HTMLElement | null;
    if (tagEl?.dataset.tag) { e.preventDefault(); onSelectTag(tagEl.dataset.tag); return; }
    const linkEl = target.closest('[data-ext-url]') as HTMLElement | null;
    if (linkEl?.dataset.extUrl) { e.preventDefault(); postHost({ cmd: 'open_external', url: linkEl.dataset.extUrl }); }
  }

  function fmtDate(ts: number): string {
    if (!ts) return '-';
    const d = new Date(ts * 1000);
    const p = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
  }
</script>

<section class="ne-pane">
  {#if !note}
    <div class="ne-empty" data-wb-empty="notes-editor">
      <div class="ne-empty-t">{wbPick(lang, '随时记录灵感与待办', 'Capture thoughts and to-dos')}</div>
      <div class="ne-empty-d">{wbPick(lang, '笔记自动保存在本地，支持待办清单与双向链接。', 'Saved automatically on your device with checklists and backlinks.')}</div>
      <div class="ne-empty-btns">
        <Button variant="primary" size="md" onclick={onCreateFirst}><Plus size={14} />{wbPick(lang, '新建第一条备忘', 'New Note')}</Button>
        <Button variant="secondary" size="md" onclick={onOpenDaily}>{wbPick(lang, '打开今日速记', "Today's Note")}</Button>
      </div>
    </div>
  {:else}
    <div class="ne-top">
      <input
        type="text"
        class="ne-title"
        value={titleDraft}
        readonly={note.archived}
        placeholder={wbPick(lang, '输入备忘录标题…', 'Note title…')}
        oninput={(e) => onChangeTitle((e.currentTarget as HTMLInputElement).value)}
      />
      <span class="ne-status {dirty ? 'is-dirty' : ''}">
        {note.archived
          ? wbPick(lang, '已归档', 'Archived')
          : saving
            ? wbPick(lang, '保存中…', 'Saving…')
            : dirty
              ? wbPick(lang, '待保存', 'Unsaved')
              : wbPick(lang, '已保存', 'Saved')}
      </span>
      <div class="ne-seg" role="group" aria-label={wbPick(lang, '视图模式', 'View mode')}>
        <button type="button" class={viewMode === 'edit' ? 'is-on' : ''} onclick={() => onChangeView('edit')} title={wbPick(lang, '纯编辑', 'Edit')}><Edit3 size={13} /></button>
        <button type="button" class={viewMode === 'split' ? 'is-on' : ''} onclick={() => onChangeView('split')} title={wbPick(lang, '双栏对照', 'Split')}><Columns2 size={13} /></button>
        <button type="button" class={viewMode === 'preview' ? 'is-on' : ''} onclick={() => onChangeView('preview')} title={wbPick(lang, '纯预览', 'Preview')}><Eye size={13} /></button>
      </div>
      <Button variant="primary" size="sm" onclick={() => { postHost({ cmd: 'copy_and_paste', text: bodyDraft }); onToast(wbPick(lang, '✓ 已贴回原窗口', '✓ Pasted back')); }} title={wbPick(lang, '复制正文并贴回呼出前的窗口 (Ctrl+Enter)', 'Paste back to previous window (Ctrl+Enter)')}>
        <Send size={13} />{wbPick(lang, '贴回', 'Paste')}
      </Button>
      <Button variant="secondary" size="sm" onclick={() => { postHost({ cmd: 'copy_text', text: bodyDraft }); onToast(wbPick(lang, '✓ 已复制 Markdown', '✓ Copied Markdown')); }} title={wbPick(lang, '复制 Markdown 内容', 'Copy Markdown')}>
        <Copy size={13} />{wbPick(lang, '复制', 'Copy')}
      </Button>
      <Button variant="ghost" size="sm" active={note.pinned} disabled={note.archived} onclick={onTogglePin} title={wbPick(lang, '置顶备忘卡片', 'Pin note')}>
        <Star size={13.5} />
      </Button>
      <Button variant="ghost" size="sm" active={moreOpen} onclick={onToggleMore} title={wbPick(lang, '排版插入与更多文件操作', 'Formatting & file actions')}>
        <SlidersHorizontal size={13} />{wbPick(lang, '工具', 'Tools')}
      </Button>
      <Button variant="danger" size="sm" onclick={onDelete} title={wbPick(lang, '永久删除文件', 'Delete file permanently')}>
        <Trash2 size={13.5} />{#if deleteArmed}{wbPick(lang, '确认', 'Confirm')}{/if}
      </Button>
    </div>

    {#if moreOpen || tagsDraft.length > 0}
      <div class="ne-bar">
        {#if moreOpen}
          <div class="ne-tools" data-notes-tools>
            {#if !note.archived}
              <button type="button" class="ne-tool" onclick={() => insertSnippet('\n- [ ] ')}><CheckSquare size={12.5} />{wbPick(lang, '待办', 'To-do')}</button>
              <button type="button" class="ne-tool" onclick={() => insertSnippet('\n## ')}><Heading2 size={12.5} />{wbPick(lang, '小节', 'Heading')}</button>
              <button type="button" class="ne-tool" onclick={() => insertSnippet('\n```\n\n```\n')}><Code2 size={12.5} />{wbPick(lang, '代码', 'Code')}</button>
              <button type="button" class="ne-tool" onclick={() => insertSnippet('[[]]')}><Link2 size={12.5} />{wbPick(lang, '双链', 'WikiLink')}</button>
              <button type="button" class="ne-tool" onclick={() => insertSnippet(`[${fmtDate(Math.floor(Date.now() / 1000))}] `)}><Clock size={12.5} />{wbPick(lang, '时间', 'Time')}</button>
              <button type="button" class="ne-tool" onclick={onSaveNow}><RotateCcw size={12} />{wbPick(lang, '立即保存', 'Save now')}</button>
            {/if}
            <button type="button" class="ne-tool" onclick={onToggleTopmost}><Pin size={12} />{topmostActive ? wbPick(lang, '取消便签置顶', 'Unpin window') : wbPick(lang, '便签置顶', 'Pin window')}</button>
            <button type="button" class="ne-tool" onclick={() => postHost({ cmd: 'open_path', path: note.path })}><ExternalLink size={12} />{wbPick(lang, '外部打开', 'Open file')}</button>
            <button type="button" class="ne-tool" onclick={onArchiveOrRestore}>
              {#if note.archived}<ArchiveRestore size={12} />{wbPick(lang, '恢复', 'Restore')}{:else}<Archive size={12} />{wbPick(lang, '归档', 'Archive')}{/if}
            </button>
          </div>
        {/if}
        <div class="ne-tags-row">
          {#each tagsDraft as tg}
            <span class="ne-chip">
              <button type="button" onclick={() => onSelectTag(tg)}>{tg}</button>
              {#if !note.archived}
                <button type="button" class="ne-chip-x" onclick={() => removeTag(tg)} aria-label={wbPick(lang, '移除标签', 'Remove tag')}><X size={11} /></button>
              {/if}
            </span>
          {/each}
          {#if !note.archived && moreOpen}
            <input
              type="text"
              class="ne-tag-in"
              bind:value={newTagInput}
              placeholder={wbPick(lang, '+ 标签回车', '+ Tag ↵')}
              maxlength={24}
              onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addTagFromInput(); } }}
            />
          {/if}
        </div>
      </div>
    {/if}

    <div class="ne-body ne-mode-{viewMode}">
      {#if viewMode !== 'preview'}
        <textarea
          bind:this={textareaEl}
          class="ne-ta"
          value={bodyDraft}
          readonly={note.archived}
          placeholder={wbPick(lang, '开始记录……支持 Markdown、- [ ] 待办、#标签、[[双向链接]]', 'Write here… supports Markdown, - [ ] tasks, #tags, and [[WikiLinks]]')}
          spellcheck="false"
          oninput={(e) => onChangeBody((e.currentTarget as HTMLTextAreaElement).value)}
          onkeydown={handleEditorKey}
        ></textarea>
      {/if}
      {#if viewMode !== 'edit'}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="ne-prev" onclick={handlePreviewClick}>{@html renderedHtml}</div>
      {/if}
    </div>

    {#if note.backlinks.length > 0}
      <div class="ne-backlinks">
        <span class="ne-bl-lbl">{wbPick(lang, '反向链接', 'Backlinks')} ({note.backlinks.length}):</span>
        {#each note.backlinks as bl}
          <button type="button" class="ne-bl-chip" onclick={() => onOpenWikiLink(bl.file_name)}>{bl.title}</button>
        {/each}
      </div>
    {/if}

    <div class="ne-meta-foot">
      <span>{note.file_name}</span>
      <span>{wordCount} {wbPick(lang, '字', 'chars')} · {lineCount} {wbPick(lang, '行', 'lines')} · {fmtDate(note.modified_secs)}</span>
    </div>
  {/if}
</section>

<style>
  .ne-pane { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--surface); }
  .ne-empty { margin: auto; max-width: 420px; text-align: center; padding: 24px; display: flex; flex-direction: column; gap: 8px; align-items: center; }
  .ne-empty-t { font-size: 16px; font-weight: 600; color: var(--text); }
  .ne-empty-d { font-size: 12.5px; color: var(--muted); line-height: 1.55; }
  .ne-empty-btns { display: flex; gap: 8px; margin-top: 8px; }
  .ne-top { display: flex; align-items: center; gap: 6px; padding: 8px 12px; border-bottom: 1px solid var(--border); flex-wrap: wrap; }
  .ne-title { flex: 1; min-width: 140px; border: 0; outline: none; background: transparent; font-size: 15px; font-weight: 600; color: var(--text); }
  .ne-status { font-size: 11.5px; color: var(--ok); white-space: nowrap; }
  .ne-status.is-dirty { color: var(--warn); }
  .ne-seg { display: inline-flex; border: 1px solid var(--border); border-radius: 6px; overflow: hidden; background: var(--canvas); }
  .ne-seg button { width: 26px; height: 26px; display: grid; place-items: center; color: var(--muted); cursor: pointer; }
  .ne-seg button.is-on { background: var(--accent-soft); color: var(--accent); }
  .ne-bar { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 12px; border-bottom: 1px solid var(--border); background: var(--canvas); flex-wrap: wrap; }
  .ne-tools { display: flex; align-items: center; gap: 4px; flex-wrap: wrap; }
  .ne-tool { display: inline-flex; align-items: center; gap: 4px; height: 24px; padding: 0 7px; border-radius: 5px; font-size: 11.5px; color: var(--text-secondary); cursor: pointer; }
  .ne-tool:hover { background: var(--hover); color: var(--text); }
  .ne-tags-row { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; }
  .ne-chip { display: inline-flex; align-items: center; gap: 3px; height: 22px; padding: 0 7px; border-radius: 99px; background: var(--accent-soft); color: var(--accent); font-size: 11.5px; }
  .ne-chip button { cursor: pointer; }
  .ne-chip-x { opacity: 0.7; display: inline-flex; }
  .ne-chip-x:hover { opacity: 1; }
  .ne-tag-in { width: 78px; height: 22px; padding: 0 6px; border: 1px dashed var(--border); border-radius: 99px; background: transparent; font-size: 11.5px; outline: none; }
  .ne-tag-in:focus { border-color: var(--accent); border-style: solid; width: 96px; }
  .ne-body { flex: 1; min-height: 0; display: grid; }
  .ne-mode-edit, .ne-mode-preview { grid-template-columns: 1fr; }
  .ne-mode-split { grid-template-columns: 1fr 1fr; }
  .ne-ta { width: 100%; height: 100%; border: 0; outline: none; resize: none; padding: 14px 16px; background: transparent; color: var(--text); font-family: var(--font-mono); font-size: 13px; line-height: 1.7; border-right: 1px solid var(--border); overflow-y: auto; }
  .ne-mode-edit .ne-ta { border-right: 0; }
  .ne-prev { padding: 14px 18px; overflow-y: auto; font-size: 13.5px; line-height: 1.65; color: var(--text); word-break: break-word; }
  .ne-prev :global(.md-h1) { font-size: 18px; font-weight: 700; margin: 4px 0 8px; }
  .ne-prev :global(.md-h2) { font-size: 15px; font-weight: 600; margin: 12px 0 6px; }
  .ne-prev :global(.md-h3) { font-size: 13.5px; font-weight: 600; margin: 8px 0 4px; }
  .ne-prev :global(.md-p) { margin: 2px 0; }
  .ne-prev :global(.md-gap) { height: 7px; }
  .ne-prev :global(.md-hr) { border: 0; border-top: 1px solid var(--border); margin: 10px 0; }
  .ne-prev :global(.md-quote) { border-left: 3px solid var(--accent); padding: 2px 10px; color: var(--text-secondary); margin: 4px 0; }
  .ne-prev :global(.md-pre) { background: var(--canvas); border: 1px solid var(--border); border-radius: 7px; padding: 8px 10px; font-family: var(--font-mono); font-size: 12px; overflow-x: auto; margin: 6px 0; }
  .ne-prev :global(.md-code) { background: var(--subtle); padding: 1px 5px; border-radius: 4px; font-family: var(--font-mono); font-size: 12px; }
  .ne-prev :global(.md-todo) { display: flex; align-items: flex-start; gap: 7px; margin: 3px 0; cursor: pointer; }
  .ne-prev :global(.md-todo input) { margin-top: 4px; accent-color: var(--accent); cursor: pointer; }
  .ne-prev :global(.md-todo.is-done span) { text-decoration: line-through; color: var(--muted); }
  .ne-prev :global(.md-li) { display: flex; gap: 7px; margin: 2px 0; }
  .ne-prev :global(.md-dot) { color: var(--accent); }
  .ne-prev :global(.md-link) { color: var(--accent); text-decoration: underline; }
  .ne-prev :global(.md-tag) { color: var(--accent); background: var(--accent-soft); padding: 0 5px; border-radius: 4px; font-size: 12px; cursor: pointer; }
  .ne-prev :global(.md-wikilink) { color: var(--ok); background: var(--ok-soft); padding: 0 6px; border-radius: 4px; font-weight: 500; cursor: pointer; }
  .ne-backlinks { display: flex; align-items: center; gap: 6px; padding: 6px 14px; border-top: 1px solid var(--border); background: var(--canvas); flex-wrap: wrap; }
  .ne-bl-lbl { font-size: 11.5px; color: var(--muted); font-weight: 500; }
  .ne-bl-chip { padding: 2px 8px; border-radius: 5px; background: var(--surface); border: 1px solid var(--border); font-size: 11.5px; color: var(--text); cursor: pointer; }
  .ne-bl-chip:hover { border-color: var(--accent); color: var(--accent); }
  .ne-meta-foot { display: flex; justify-content: space-between; gap: 8px; padding: 4px 14px; border-top: 1px solid var(--border); font-size: 11px; color: var(--muted); background: var(--sidebar); flex-wrap: wrap; }
</style>
