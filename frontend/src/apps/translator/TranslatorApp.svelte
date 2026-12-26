<script lang="ts">
  import { onMount } from 'svelte';
  import { applyThemeClass, installErrorTelemetry, postHost } from '../../lib/ipc';
  import type { ContextMenuItem } from '../../lib/types';
  import ContextMenu from '../../lib/ui/ContextMenu.svelte';
  import WorkbenchFooter from '../clipboard/WorkbenchFooter.svelte';
  import {
    buildTranslatorShortcuts, isTextEntryTarget, resolveWorkbenchLang, wbPick, type WorkbenchLang,
  } from '../clipboard/workbenchUx';
  import EngineResultCard, { type EngineResult } from './EngineResultCard.svelte';
  import TranslatorDrawer, { type HistItem, type WordItem } from './TranslatorDrawer.svelte';
  import TranslatorHeader, { computeSwappedLangs, speakTranslatorText } from './TranslatorHeader.svelte';
  import TranslatorSourceCard from './TranslatorSourceCard.svelte';

  interface TranslateBatch {
    source_text: string;
    target_lang: string;
    trace_id?: string;
    results: EngineResult[];
  }

  let { lang: propLang }: { lang?: WorkbenchLang } = $props();
  const boot = (window.__TOMOYO_TR_INIT__ ?? {}) as {
    theme?: string; language?: string; lang?: string; text?: string; target_lang?: string;
    engines?: string[]; history?: HistItem[]; wordbook?: WordItem[];
  };

  let lang = $derived(resolveWorkbenchLang(propLang, boot.language, boot.lang));
  let srcLang = $state('auto');
  let tgtLang = $state(boot.target_lang || 'auto');
  let style = $state('standard');
  let sourceText = $state(boot.text || '');
  let autoTranslate = $state(true);
  let optionsOpen = $state(false);
  let loading = $state(false);
  let batch = $state<TranslateBatch | null>(null);
  let history = $state<HistItem[]>(Array.isArray(boot.history) ? boot.history : []);
  let wordbook = $state<WordItem[]>(Array.isArray(boot.wordbook) ? boot.wordbook : []);
  let drawer = $state<'wordbook' | 'history' | null>(null);
  let drawerQuery = $state('');
  let pinnedTop = $state(false);
  let clearArmed = $state(false);
  let toast = $state('');
  let ctxMenu = $state({ open: false, x: 0, y: 0 });
  let srcEl: HTMLTextAreaElement | undefined = $state();
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let reqSeq = 0;

  let primaryTranslation = $derived(batch?.results?.find((r) => r.ok && r.translated)?.translated || '');
  let effectiveToast = $derived(
    toast || wbPick(lang, '输入或粘贴文本即可多源对照翻译', 'Paste or type text to compare translations'),
  );
  let footerHints = $derived(
    buildTranslatorShortcuts({
      lang,
      hasSource: Boolean(sourceText.trim()),
      hasResult: Boolean(primaryTranslation),
      drawerOpen: drawer !== null,
      optionsOpen,
    }),
  );

  function isSaved(word: string): boolean {
    const low = word.trim().toLowerCase();
    return !!low && wordbook.some((w) => w.word.toLowerCase() === low);
  }

  async function runTranslate() {
    const clean = sourceText.trim();
    if (!clean) { toast = wbPick(lang, '请先输入或粘贴待翻译文本', 'Enter or paste text to translate'); return; }
    if (!window.tomoyo?.callPlugin) { toast = wbPick(lang, '翻译插件后端未连接', 'Translator backend offline'); return; }
    const seq = ++reqSeq;
    loading = true;
    toast = wbPick(lang, '正在并行请求翻译引擎…', 'Translating across engines…');
    try {
      const res = await window.tomoyo.callPlugin<{
        data?: TranslateBatch;
        store?: { history?: HistItem[]; wordbook?: WordItem[] };
      }>('translate', { text: clean, source_lang: srcLang, target_lang: tgtLang, style });
      if (seq !== reqSeq) return;
      if (Array.isArray(res?.store?.history)) history = res.store.history;
      if (Array.isArray(res?.store?.wordbook)) wordbook = res.store.wordbook;
      batch = res?.data || null;
      const okCount = (batch?.results || []).filter((r) => r.ok).length;
      toast = wbPick(
        lang,
        `✓ 翻译完成（${okCount}/${batch?.results?.length || 0} 引擎成功）`,
        `✓ Translated (${okCount}/${batch?.results?.length || 0} engines)`,
      );
    } catch (err) {
      if (seq !== reqSeq) return;
      toast = `${wbPick(lang, '翻译失败：', 'Translation failed: ')}${String(err)}`;
    } finally {
      if (seq === reqSeq) loading = false;
    }
  }

  function onSourceInput() {
    if (!autoTranslate) return;
    if (debounceTimer) clearTimeout(debounceTimer);
    if (!sourceText.trim()) { ++reqSeq; loading = false; batch = null; return; }
    debounceTimer = setTimeout(runTranslate, 480);
  }

  function swapLangs() {
    const det = batch?.results?.find((r) => r.ok && r.detected_lang)?.detected_lang;
    [srcLang, tgtLang] = computeSwappedLangs(srcLang, tgtLang, det);
    if (sourceText.trim()) void runTranslate();
  }

  function copyTxt(text: string, label: string) {
    if (!text) return;
    postHost({ cmd: 'copy_text', text });
    toast = wbPick(lang, `✓ 已复制${label}（${text.length} 字）`, `✓ Copied ${label} (${text.length} chars)`);
  }

  function speakTxt(text: string, langHint = '') {
    const msg = speakTranslatorText(text, langHint, lang);
    if (msg) toast = msg;
  }

  async function saveWord(r: EngineResult) {
    const src = (batch?.source_text || sourceText).trim();
    if (!src || !r.translated || !window.tomoyo?.callPlugin) return;
    try {
      const res = await window.tomoyo.callPlugin<{ history?: HistItem[]; wordbook?: WordItem[] }>('save_word', {
        word: src, translation: r.translated, phonetic: r.phonetic || '', note: r.engine_name,
      });
      if (Array.isArray(res?.history)) history = res.history;
      if (Array.isArray(res?.wordbook)) wordbook = res.wordbook;
      toast = wbPick(lang, '★ 已收藏到生词本', '★ Saved to wordbook');
    } catch (err) {
      toast = `${wbPick(lang, '收藏失败：', 'Save failed: ')}${String(err)}`;
    }
  }

  async function deleteWord(word: string) {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const res = await window.tomoyo.callPlugin<{ history?: HistItem[]; wordbook?: WordItem[] }>('delete_word', { word });
      if (Array.isArray(res?.history)) history = res.history;
      if (Array.isArray(res?.wordbook)) wordbook = res.wordbook;
      toast = wbPick(lang, '已从生词本移除', 'Removed from wordbook');
    } catch (err) {
      toast = `${wbPick(lang, '移除失败：', 'Remove failed: ')}${String(err)}`;
    }
  }

  function togglePin() {
    pinnedTop = !pinnedTop;
    postHost({ cmd: 'toggle_pin_topmost' });
  }

  async function clearHistory() {
    if (!clearArmed) {
      clearArmed = true;
      setTimeout(() => { clearArmed = false; }, 3500);
      return;
    }
    clearArmed = false;
    if (!window.tomoyo?.callPlugin) return;
    try {
      const res = await window.tomoyo.callPlugin<{ history?: HistItem[]; wordbook?: WordItem[] }>('clear_history', {});
      if (Array.isArray(res?.history)) history = res.history;
      if (Array.isArray(res?.wordbook)) wordbook = res.wordbook;
      toast = wbPick(lang, '已清空翻译历史', 'Cleared translation history');
    } catch (err) {
      toast = `${wbPick(lang, '清空失败：', 'Clear failed: ')}${String(err)}`;
    }
  }

  let srcMenuItems = $derived<ContextMenuItem[]>([
    { id: 'translate', label: wbPick(lang, '立即翻译', 'Translate now'), shortcut: 'Ctrl+Enter', disabled: !sourceText.trim() },
    { id: 'copy', label: wbPick(lang, '复制原文', 'Copy source'), shortcut: 'Ctrl+C', disabled: !sourceText.trim() },
    { id: 'speak', label: wbPick(lang, '朗读原文', 'Read aloud'), disabled: !sourceText.trim() },
    { id: 'sep1', label: '', separator: true },
    { id: 'clear', label: wbPick(lang, '清空输入区', 'Clear input'), danger: true, disabled: !sourceText },
  ]);

  async function hydrateFromPlugin(initialQuery = '') {
    if (!window.tomoyo?.callPlugin) return;
    try {
      const data = await window.tomoyo.callPlugin<{
        text?: string; target_lang?: string; history?: HistItem[]; wordbook?: WordItem[];
      }>('get_init', { initial_query: initialQuery });
      if (data && typeof data === 'object') {
        if (typeof data.target_lang === 'string' && data.target_lang) tgtLang = data.target_lang;
        if (Array.isArray(data.history)) history = data.history;
        if (Array.isArray(data.wordbook)) wordbook = data.wordbook;
        if (typeof data.text === 'string' && data.text.trim()) {
          sourceText = data.text;
          void runTranslate();
        } else srcEl?.focus();
      }
    } catch (err) {
      toast = `${wbPick(lang, '初始化翻译插件失败：', 'Init failed: ')}${String(err)}`;
    }
  }

  onMount(() => {
    installErrorTelemetry('translator');
    applyThemeClass(window.tomoyo?.theme || boot.theme || 'dark');
    if (window.tomoyo?.callPlugin) {
      void hydrateFromPlugin(window.tomoyo.initialQuery || boot.text || '');
      window.tomoyo.onEnter?.((action) => {
        if (action && typeof action.payload === 'string') void hydrateFromPlugin(action.payload);
      });
    } else if (sourceText.trim()) void runTranslate();
    else srcEl?.focus();

    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key === 'Enter') { e.preventDefault(); void runTranslate(); }
      else if (mod && e.shiftKey && e.key.toLowerCase() === 'c' && primaryTranslation) {
        e.preventDefault(); copyTxt(primaryTranslation, wbPick(lang, '译文', 'translation'));
      } else if (mod && !e.shiftKey && e.key.toLowerCase() === 'c' && !isTextEntryTarget(e.target) && !window.getSelection()?.toString() && primaryTranslation) {
        e.preventDefault(); copyTxt(primaryTranslation, wbPick(lang, '译文', 'translation'));
      } else if (mod && e.shiftKey && e.key.toLowerCase() === 't') { e.preventDefault(); togglePin(); }
      else if (e.key === 'Escape' && !e.defaultPrevented) {
        if (ctxMenu.open) ctxMenu.open = false;
        else if (drawer && drawerQuery.trim()) drawerQuery = '';
        else if (drawer) drawer = null;
        else if (optionsOpen) optionsOpen = false;
        else postHost({ cmd: 'close' });
      }
    };
    window.addEventListener('keydown', onKey);
    return () => { window.removeEventListener('keydown', onKey); };
  });
</script>

<div class="wb-shell">
  <TranslatorHeader
    {lang} {srcLang} {tgtLang} {style} bind:autoTranslate {optionsOpen} {loading} {drawer} {pinnedTop}
    onChangeSrc={(v) => { srcLang = v; if (sourceText.trim()) void runTranslate(); }}
    onChangeTgt={(v) => { tgtLang = v; if (sourceText.trim()) void runTranslate(); }}
    onChangeStyle={(v) => { style = v; if (sourceText.trim()) void runTranslate(); }}
    onSwap={swapLangs}
    onTranslate={() => void runTranslate()}
    onToggleOptions={() => (optionsOpen = !optionsOpen)}
    onToggleDrawer={(m) => { drawerQuery = ''; drawer = drawer === m ? null : m; }}
    onOpenSettings={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.translate' })}
    onTogglePin={togglePin}
    onClose={() => postHost({ cmd: 'close' })}
  />

  <div class="tr-body">
    <section class="tr-main">
      <TranslatorSourceCard
        {lang} bind:sourceText bind:srcEl
        onInput={onSourceInput}
        onSpeak={() => speakTxt(sourceText)}
        onCopy={() => copyTxt(sourceText, wbPick(lang, '原文', 'source'))}
        onClear={() => { sourceText = ''; batch = null; srcEl?.focus(); }}
        onContextMenu={(e) => { e.preventDefault(); ctxMenu = { open: true, x: e.clientX, y: e.clientY }; }}
      />

      <div class="res-stack">
        {#if loading}
          {#each [1, 2] as _}
            <div class="t-card eng-card">
              <div class="t-skeleton" style="width:120px;height:14px;margin-bottom:10px"></div>
              <div class="t-skeleton" style="width:88%;height:15px;margin-bottom:7px"></div>
              <div class="t-skeleton" style="width:62%;height:15px"></div>
            </div>
          {/each}
        {:else if batch}
          {#each batch.results as r}
            <EngineResultCard
              result={r} targetLang={batch.target_lang} saved={isSaved(batch.source_text)}
              onCopy={copyTxt} onSaveWord={saveWord} onSpeak={speakTxt}
            />
          {/each}
        {:else}
          <div class="wb-empty tr-empty" data-wb-empty="translator">
            {wbPick(lang, '输入或粘贴文本后自动并行翻译，也可按 Ctrl+Enter 立即执行。', 'Type or paste text to translate automatically, or press Ctrl+Enter.')}
          </div>
        {/if}
      </div>
    </section>

    {#if drawer}
      <TranslatorDrawer
        {lang} mode={drawer} {wordbook} {history} bind:query={drawerQuery} {clearArmed}
        onClearHistory={clearHistory}
        onDeleteWord={deleteWord}
        onLoadEntry={(txt, target) => { sourceText = txt; if (target) tgtLang = target; if (txt.trim()) void runTranslate(); }}
        onClose={() => { drawer = null; drawerQuery = ''; }}
      />
    {/if}
  </div>

  <WorkbenchFooter workbench="translator" toast={effectiveToast} hints={footerHints} />
</div>

<ContextMenu
  open={ctxMenu.open} x={ctxMenu.x} y={ctxMenu.y} items={srcMenuItems}
  onselect={(id) => {
    if (id === 'translate') void runTranslate();
    else if (id === 'copy') copyTxt(sourceText, wbPick(lang, '原文', 'source'));
    else if (id === 'speak') speakTxt(sourceText);
    else if (id === 'clear') { sourceText = ''; batch = null; srcEl?.focus(); }
  }}
  onclose={() => (ctxMenu.open = false)}
/>

<style>
  .tr-body { flex: 1; display: flex; min-height: 0; overflow: hidden; }
  .tr-main { flex: 1; overflow-y: auto; padding: 14px 16px; display: flex; flex-direction: column; gap: 12px; min-width: 0; }
  .res-stack { display: flex; flex-direction: column; gap: 10px; }
  .eng-card { padding: 12px 14px; }
  .tr-empty { border: 1px dashed var(--border); border-radius: 10px; background: var(--surface); padding: 22px 16px; }
</style>
