<script lang="ts">
  import { onMount } from 'svelte';
  import { copyResult, saveResultNote, openTranslation } from '../../lib/resultActions';
  import {
    Copy, Download, ExternalLink, FileCode2, Languages, ListX, Pin, RefreshCw,
    Scissors, Settings, SlidersHorizontal, Sparkles, Table2, WrapText, X,
  } from '@lucide/svelte';
  import { applyThemeClass, installErrorTelemetry, postHost } from '../../lib/ipc';
  import Button from '../../lib/ui/Button.svelte';
  import WorkbenchFooter from '../clipboard/WorkbenchFooter.svelte';
  import { buildOcrShortcuts, isTextEntryTarget, resolveWorkbenchLang, wbPick, type WorkbenchLang } from '../clipboard/workbenchUx';
  import OcrImageStage from './OcrImageStage.svelte';
  import OcrSmartActions from './OcrSmartActions.svelte';
  import { computeOcrBoxSelection, formatOcrDims, formatOcrTsv, mergeOcrSingleLine, stripOcrBlankLines, type OcrBoot, type OcrBox } from './ocrHelpers';
  import { detectOcrContentKind, toCsvTable, toFencedCodeBlock, toLatexBlock, toMarkdownTable, type OcrSmartAction } from './ocrStructured';

  let { lang: propLang }: { lang?: WorkbenchLang } = $props();
  const initialBoot = (window.__TOMOYO_OCR_DATA__ ?? {}) as OcrBoot;
  let boot = $state<OcrBoot>({ ...initialBoot });
  let lang = $derived(resolveWorkbenchLang(propLang, boot.language, boot.lang));

  let text = $state(initialBoot.text || '');
  let showingRaw = $state(false), actualZoom = $state(false), pinnedTop = $state(false);
  let imgLoaded = $state(false), imgError = $state(false), engineBusy = $state(false);
  let showBoxes = $state(true), moreToolsOpen = $state(false);
  let activeBoxIdx = $state<number | null>(null), hoveredBoxIdx = $state<number | null>(null);
  let natDims = $state<[number, number]>([0, 0]);
  let toast = $state('');
  let taEl: HTMLTextAreaElement | undefined = $state();

  let boxes = $derived(Array.isArray(boot.boxes) ? boot.boxes : []);
  let svgW = $derived(boot.src_dims?.[0] || natDims[0]);
  let svgH = $derived(boot.src_dims?.[1] || natDims[1]);
  let hasTsvTable = $derived(Boolean(boot.tsv_text?.includes('\t') || / {2,}/.test(text)));
  let previewIdx = $derived(hoveredBoxIdx ?? activeBoxIdx);
  let previewBox = $derived(previewIdx !== null ? boxes[previewIdx] ?? null : null);
  let dimsLabel = $derived(formatOcrDims(boot.src_dims, boot.proc_dims));
  let lineCount = $derived(text ? text.split(/\r?\n/).filter((l) => l.trim().length > 0).length : 0);
  let imgName = $derived((boot.image_path || '').split(/[\\/]/).pop() || wbPick(lang, '原图对照', 'Source image'));
  let hasText = $derived(Boolean(text.trim()));
  let contentKind = $derived(detectOcrContentKind(text, boxes, boot.tsv_text));
  let hasOverlay = $derived(Boolean(moreToolsOpen || activeBoxIdx !== null || actualZoom));
  let effectiveToast = $derived(
    toast || (hasText
      ? wbPick(lang, '识别结果就绪，可直接编辑或复制', 'Recognized text ready to edit or copy')
      : wbPick(lang, '截取屏幕识别文字后，将在此对照审校', 'Capture screen text with OCR to review and edit here')),
  );
  let footerHints = $derived(buildOcrShortcuts({ lang, hasText, hasBoxes: boxes.length > 0, hasOverlay }));

  function applyBootResult(data: OcrBoot, nextToast: string) {
    boot = { ...boot, ...data };
    imgError = false; showingRaw = false; activeBoxIdx = null; hoveredBoxIdx = null;
    text = data.text || '';
    toast = nextToast;
  }

  async function hydrateFromPlugin(fallbackImg = '') {
    if (!window.tomoyo?.callPlugin) return;
    const raw = String(fallbackImg || '').trim();
    if (raw.startsWith('recognize:')) {
      const imgPath = raw.slice('recognize:'.length).trim();
      engineBusy = true;
      toast = wbPick(lang, '正在识别图片中的文字…', 'Recognizing text from image…');
      try {
        const res = await window.tomoyo.callPlugin<OcrBoot>('re_recognize', { image_path: imgPath });
        if (res && typeof res === 'object') {
          imgLoaded = false;
          applyBootResult(res, res.text
            ? wbPick(lang, `✓ ${res.lang_tag || 'OCR'} 识别完成（${res.elapsed_ms || 0} ms）`, `✓ Recognized via ${res.lang_tag || 'OCR'} (${res.elapsed_ms || 0} ms)`)
            : wbPick(lang, '未在截图中检测到可读文字', 'No readable text detected in capture'));
        }
      } catch (err) { toast = `${wbPick(lang, '识别失败：', 'OCR failed: ')}${String(err)}`; }
      finally { engineBusy = false; }
      return;
    }
    try {
      const data = await window.tomoyo.callPlugin<OcrBoot>('get_last_ocr', { image_path: raw });
      if (data && typeof data === 'object') {
        imgLoaded = false;
        applyBootResult(data, data.text
          ? wbPick(lang, '识别结果就绪，可直接编辑或复制', 'Recognized text ready to edit or copy')
          : wbPick(lang, '截取屏幕识别文字后，将在此对照审校', 'Capture screen text with OCR to review here'));
      }
    } catch (err) { toast = `${wbPick(lang, '加载识别结果失败：', 'Load failed: ')}${String(err)}`; }
  }

  async function installPpocr() {
    if (!window.tomoyo?.callPlugin || engineBusy) return;
    engineBusy = true;
    toast = wbPick(lang, '正在下载离线高精度模型（约 16 MB）…', 'Downloading offline PP-OCRv4 models (~16 MB)…');
    try {
      await window.tomoyo.callPlugin('install_ppocr_models', {});
      boot = { ...boot, ppocr_installed: true };
      if (boot.image_path) {
        const res = await window.tomoyo.callPlugin<OcrBoot>('re_recognize', { image_path: boot.image_path, engine: 'ppocr' });
        if (res && typeof res === 'object') applyBootResult(res, wbPick(lang, '✓ 已安装高精度引擎并重新识别', '✓ Installed PP-OCRv4 and re-recognized'));
      } else toast = wbPick(lang, '✓ 已安装高精度离线引擎', '✓ Installed PP-OCRv4 offline engine');
    } catch (err) { toast = `${wbPick(lang, '安装模型失败：', 'Install failed: ')}${String(err)}`; }
    finally { engineBusy = false; }
  }

  async function reRecognizeWith(eng: 'ppocr' | 'winrt') {
    if (!window.tomoyo?.callPlugin || !boot.image_path || engineBusy) return;
    engineBusy = true;
    toast = wbPick(lang, `正在切换 ${eng === 'ppocr' ? 'PP-OCRv4' : 'WinRT'} 重新识别…`, `Re-recognizing with ${eng === 'ppocr' ? 'PP-OCRv4' : 'WinRT'}…`);
    try {
      const res = await window.tomoyo.callPlugin<OcrBoot>('re_recognize', { image_path: boot.image_path, engine: eng });
      if (res && typeof res === 'object') applyBootResult(res, wbPick(lang, `✓ 已切换 ${res.lang_tag || eng} 重识`, `✓ Re-recognized with ${res.lang_tag || eng}`));
    } catch (err) { toast = `${wbPick(lang, '重新识别失败：', 'Re-recognize failed: ')}${String(err)}`; }
    finally { engineBusy = false; }
  }

  let noteBusy = $state(false);
  let actionSeq = 0;
  async function commitResult(content: string, label: string, note = false) {
    if (!content || (note && noteBusy)) return;
    const id = ++actionSeq;
    if (note) noteBusy = true;
    const message = note ? await saveResultNote(content, lang === 'en') : await copyResult(content, label, lang === 'en');
    if (note) noteBusy = false;
    if (id === actionSeq) toast = message;
  }

  function copyAll() {
    void commitResult(text, wbPick(lang, '全文', 'full text'));
  }

  function copySelection() {
    const sel = taEl ? text.substring(taEl.selectionStart, taEl.selectionEnd) : '';
    if (!sel) { toast = wbPick(lang, '请先在右侧文本框划选文字', 'Select text on the right first'); return; }
    void commitResult(sel, wbPick(lang, '选中文字', 'selection'));
    moreToolsOpen = false;
  }

  function copyTsv() {
    const out = formatOcrTsv(boot.tsv_text, text);
    if (!out.trim()) { toast = wbPick(lang, '当前没有可复制的表格内容', 'No table content to copy'); return; }
    void commitResult(out, wbPick(lang, '表格', 'table'));
    moreToolsOpen = false;
  }

  function copyBox(b: OcrBox) {
    void commitResult(b.text, wbPick(lang, '文字块', 'text block'));
  }

  function focusBox(i: number, copyNow = false) {
    const b = boxes[i];
    if (!b) return;
    activeBoxIdx = i;
    if (copyNow) { copyBox(b); return; }
    if (!taEl) return;
    const { start, end, lineIdx } = computeOcrBoxSelection(text, b);
    taEl.focus();
    taEl.setSelectionRange(start, end);
    const lh = parseFloat(getComputedStyle(taEl).lineHeight) || 23;
    taEl.scrollTop = Math.max(0, lineIdx * lh - taEl.clientHeight * 0.35);
    toast = wbPick(lang, `定位第 ${lineIdx + 1} 行：${b.text.slice(0, 28)}`, `Line ${lineIdx + 1}: ${b.text.slice(0, 28)}`);
  }

  async function translateText() {
    const sel = taEl ? text.substring(taEl.selectionStart, taEl.selectionEnd).trim() : '';
    const target = sel || text.trim();
    if (!target) { toast = wbPick(lang, '当前没有可翻译的文字', 'No text available to translate'); return; }
    const id = ++actionSeq;
    const message = await openTranslation(target, lang === 'en');
    if (id === actionSeq) toast = message;
  }

  function activeTarget(): { src: string; useSpatial: boolean } {
    const sel = taEl ? text.substring(taEl.selectionStart, taEl.selectionEnd).trim() : '';
    return sel ? { src: sel, useSpatial: false } : { src: text, useSpatial: true };
  }

  function runStructured(act: OcrSmartAction) {
    const { src, useSpatial } = activeTarget();
    const spBoxes = useSpatial ? boxes : undefined, spTsv = useSpatial ? boot.tsv_text : undefined;
    if (act === 'md-table') {
      const md = toMarkdownTable(src, spBoxes, spTsv);
      if (!md) { toast = wbPick(lang, '当前没有可转换的表格内容', 'No table content to convert'); return; }
      void commitResult(md, wbPick(lang, ' Markdown 表格', 'Markdown table'));
    } else if (act === 'csv-table') {
      const csv = toCsvTable(src, spBoxes, spTsv);
      if (!csv) { toast = wbPick(lang, '当前没有可导出的 CSV 数据', 'No CSV data to export'); return; }
      void commitResult(csv, ' CSV');
    } else if (act === 'latex') {
      const out = toLatexBlock(src);
      if (!out) { toast = wbPick(lang, '当前没有可转换的公式文本', 'No formula text to convert'); return; }
      void commitResult(out, wbPick(lang, ' LaTeX 公式', 'LaTeX block'));
    } else if (act === 'code-block') {
      const out = toFencedCodeBlock(src);
      if (!out) { toast = wbPick(lang, '当前没有可转换的代码片段', 'No code snippet to format'); return; }
      void commitResult(out, wbPick(lang, '代码块', 'code block'));
    } else {
      const raw = src.trim().slice(0, 5200);
      if (!raw) { toast = wbPick(lang, '当前没有可诊断的报错文本', 'No error text to diagnose'); return; }
      void copyResult(toFencedCodeBlock(raw), wbPick(lang, '报错信息', 'error snippet'), lang === 'en');
      postHost({ cmd: 'open_plugin_ui', plugin_id: 'dev.tomoyo.ai', query: `fix:\n${raw}` });
      toast = wbPick(lang, `✓ 已复制报错并发送 ${raw.length} 字到 AI 诊断`, `✓ Copied & sent ${raw.length} chars to AI Diagnosis`);
      moreToolsOpen = false;
    }
  }

  function polishWithAi() {
    const target = activeTarget().src.trim().slice(0, 5500);
    if (!target) { toast = wbPick(lang, '当前没有可精校的文字', 'No text available for AI polish'); return; }
    postHost({ cmd: 'open_plugin_ui', plugin_id: 'dev.tomoyo.ai', query: `polish:\n${target}` });
    toast = wbPick(lang, `已发送 ${target.length} 字到 AI 精校`, `Sent ${target.length} chars to AI`);
    moreToolsOpen = false;
  }

  function togglePin() { pinnedTop = !pinnedTop; postHost({ cmd: 'toggle_pin_topmost' }); }

  onMount(() => {
    installErrorTelemetry('ocr_viewer');
    applyThemeClass(window.tomoyo?.theme || boot.theme || 'dark');
    if (window.tomoyo?.callPlugin) {
      void hydrateFromPlugin(window.tomoyo.initialQuery || boot.image_path || '');
      window.tomoyo.onEnter?.((action) => { if (action?.initial) return; if (action?.payload) void hydrateFromPlugin(action.payload); });
    }
    const onKey = (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      if (mod && e.shiftKey && k === 'c' && hasText) { e.preventDefault(); copyAll(); }
      else if (mod && e.shiftKey && k === 'm' && hasText) { e.preventDefault(); runStructured('md-table'); }
      else if (mod && e.shiftKey && k === 'l' && hasText) { e.preventDefault(); runStructured('latex'); }
      else if (mod && e.shiftKey && k === 'a' && hasText) { e.preventDefault(); runStructured('ai-diag'); }
      else if (mod && !e.shiftKey && k === 'c' && !isTextEntryTarget(e.target) && !window.getSelection()?.toString() && hasText) {
        e.preventDefault(); copyAll();
      } else if (mod && e.shiftKey && k === 't') { e.preventDefault(); togglePin(); }
      else if (e.key === 'Escape' && !e.defaultPrevented) {
        if (moreToolsOpen) moreToolsOpen = false;
        else if (activeBoxIdx !== null) { activeBoxIdx = null; hoveredBoxIdx = null; }
        else if (actualZoom) actualZoom = false;
        else postHost({ cmd: 'close' });
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
</script>

<div class="wb-shell" role="presentation" onclick={(e) => { if (moreToolsOpen && !(e.target as HTMLElement | null)?.closest?.('.more-wrap')) moreToolsOpen = false; }}>
  <header class="wb-head">
    <div class="ocr-meta" title={`${boot.lang_tag || 'OCR'} · ${dimsLabel} · ${boot.elapsed_ms || 0} ms`}>
      <strong>{wbPick(lang, 'OCR 审校与编辑', 'OCR Review & Edit')}</strong>
      <span class="t-pill">{boot.lang_tag || 'OCR'}</span>
      {#if hasText}<span class="t-pill">{lineCount} {wbPick(lang, '行', 'lines')} · {text.length} {wbPick(lang, '字', 'chars')}</span>{/if}
    </div>
    <div class="ocr-acts">
      <Button variant="primary" size="sm" disabled={!hasText} onclick={copyAll}><Copy size={13} />{wbPick(lang, '复制全文', 'Copy all')}</Button>
      {#if hasTsvTable}<Button variant="secondary" size="sm" onclick={copyTsv}><Table2 size={13} />{wbPick(lang, '复制表格', 'Copy table')}</Button>{/if}
      <Button variant="secondary" size="sm" disabled={!hasText} onclick={translateText}><Languages size={13} />{wbPick(lang, '一键翻译', 'Translate')}</Button>
      <Button variant="ghost" size="sm" disabled={!hasText || noteBusy} onclick={() => void commitResult(text, '', true)}>{wbPick(lang, '存为便签', 'Save to Notes')}</Button>
      <div class="more-wrap">
        <Button variant="ghost" size="sm" active={moreToolsOpen} onclick={() => (moreToolsOpen = !moreToolsOpen)}>
          <SlidersHorizontal size={13} />{wbPick(lang, '更多处理', 'Tools')}
        </Button>
        <div class="ocr-more-pop t-card" class:is-open={moreToolsOpen} data-ocr-more>
          <Button variant="ghost" size="sm" onclick={copySelection}><Scissors size={13} />{wbPick(lang, '复制选中', 'Copy selection')}</Button>
          {#if !hasTsvTable}<Button variant="ghost" size="sm" onclick={copyTsv}><Table2 size={13} />{wbPick(lang, '复制表格', 'Copy table')}</Button>{/if}
          <Button variant="ghost" size="sm" onclick={() => { text = mergeOcrSingleLine(text); toast = wbPick(lang, '已合并为单行', 'Merged into single line'); moreToolsOpen = false; }}>
            <WrapText size={13} />{wbPick(lang, '合并单行', 'Single line')}
          </Button>
          <Button variant="ghost" size="sm" onclick={() => { text = stripOcrBlankLines(text); toast = wbPick(lang, '已清理空白行', 'Removed blank lines'); moreToolsOpen = false; }}>
            <ListX size={13} />{wbPick(lang, '去空行', 'Strip blanks')}
          </Button>
          <Button variant="ghost" size="sm" active={showingRaw} onclick={() => { showingRaw = !showingRaw; text = showingRaw ? (boot.raw_text || boot.text || '') : (boot.text || ''); }}>
            <FileCode2 size={13} />{showingRaw ? wbPick(lang, '清洗文本', 'Cleaned text') : wbPick(lang, '原始输出', 'Raw output')}
          </Button>
          <Button variant="ghost" size="sm" onclick={polishWithAi}><Sparkles size={13} />{wbPick(lang, 'AI 精校', 'AI polish')}</Button>
          {#if !boot.ppocr_installed}
            <Button variant="ghost" size="sm" disabled={engineBusy} onclick={installPpocr}>
              <Download size={13} />{engineBusy ? wbPick(lang, '下载中…', 'Downloading…') : wbPick(lang, '安装高精度引擎', 'Install PP-OCRv4')}
            </Button>
          {:else}
            {@const nextEng = boot.lang_tag === 'PP-OCRv4' ? 'winrt' : 'ppocr'}
            <Button variant="ghost" size="sm" disabled={engineBusy || !boot.image_path} onclick={() => void reRecognizeWith(nextEng)}>
              <RefreshCw size={13} />{engineBusy ? wbPick(lang, '重识中…', 'Running…') : nextEng === 'winrt' ? wbPick(lang, '切 WinRT 重识', 'Use WinRT') : wbPick(lang, '切 PP-OCRv4 重识', 'Use PP-OCRv4')}
            </Button>
          {/if}
          {#if boot.image_path}
            <Button variant="ghost" size="sm" onclick={() => boot.image_path && postHost({ cmd: 'open_path', path: boot.image_path })}>
              <ExternalLink size={13} />{wbPick(lang, '打开原图', 'Open image')}
            </Button>
          {/if}
        </div>
      </div>
      <Button variant="icon" size="sm" title={wbPick(lang, 'OCR 插件设置', 'OCR settings')} onclick={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.ocr' })}><Settings size={14} /></Button>
      <Button variant="icon" size="sm" active={pinnedTop} title={wbPick(lang, '置顶', 'Pin on top')} onclick={togglePin}><Pin size={14} /></Button>
      <Button variant="icon" size="sm" title={wbPick(lang, '关闭', 'Close')} onclick={() => postHost({ cmd: 'close' })}><X size={14} /></Button>
    </div>
  </header>

  <div class="ocr-work">
    <OcrImageStage
      {lang} {imgName} imageUrl={boot.image_url} {imgLoaded} {imgError} {engineBusy} {actualZoom} {showBoxes}
      {boxes} {svgW} {svgH} {activeBoxIdx} {hoveredBoxIdx} {previewBox}
      onToggleBoxes={() => (showBoxes = !showBoxes)}
      onToggleZoom={() => (actualZoom = !actualZoom)}
      onImgLoad={(e) => {
        const el = e.currentTarget as HTMLImageElement;
        imgLoaded = true; imgError = false;
        if (el.naturalWidth > 0 && el.naturalHeight > 0) natDims = [el.naturalWidth, el.naturalHeight];
      }}
      onImgError={() => { imgLoaded = false; imgError = true; }}
      onFocusBox={focusBox}
      onCopyBox={copyBox}
      onHoverBox={(idx) => (hoveredBoxIdx = idx)}
    />

    <section class="pane-txt">
      <div class="pane-bar">
        <span>{wbPick(lang, '识别文本（可直接修改、划选、复制）', 'Recognized text (editable)')}</span>
        <span class="t-pill">{showingRaw ? wbPick(lang, '原始输出', 'Raw') : wbPick(lang, '智能清洗', 'Cleaned')}</span>
      </div>
      <OcrSmartActions {lang} kind={contentKind} {hasText} onAction={runStructured} />
      {#if boot.lang_note}<div class="warn-bar">⚠ {boot.lang_note}</div>{/if}
      <textarea
        bind:this={taEl} bind:value={text} spellcheck="false"
        placeholder={wbPick(lang, '识别出的文字会显示在这里，可直接修改或复制…', 'Recognized text appears here for editing and copying…')}
      ></textarea>
    </section>
  </div>

  <WorkbenchFooter workbench="ocr" toast={effectiveToast} hints={footerHints} />
</div>

<style>
  .ocr-meta, .ocr-acts { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .more-wrap { position: relative; }
  .ocr-more-pop {
    display: none; position: absolute; right: 0; top: calc(100% + 6px); z-index: 50;
    padding: 6px; min-width: 170px; flex-direction: column; align-items: stretch; gap: 3px;
    box-shadow: var(--shadow-pop);
  }
  .ocr-more-pop.is-open { display: flex; }
  .ocr-work { flex: 1; display: flex; min-height: 0; overflow: hidden; }
  .pane-txt { flex: 1; display: flex; flex-direction: column; background: var(--surface); min-width: 0; }
  .pane-bar {
    height: 36px; padding: 0 12px; display: flex; align-items: center; justify-content: space-between;
    background: var(--sidebar); border-bottom: 1px solid var(--border); font-size: 12px; color: var(--muted); gap: 8px;
  }
  .warn-bar { margin: 10px 12px 0; padding: 8px 11px; border-radius: 8px; background: var(--warn-soft); border: 1px solid var(--warn); color: var(--warn); font-size: 12px; }
  .pane-txt textarea {
    flex: 1; width: 100%; border: 0; outline: none; resize: none; padding: 14px 16px;
    background: transparent; color: var(--text); font-family: var(--font-ui); font-size: 13.5px; line-height: 1.7;
  }
</style>
