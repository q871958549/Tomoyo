<script lang="ts">
  import { onMount } from 'svelte';
  import {
    Copy, Download, ExternalLink, FileCode2, Languages, ListX, Maximize2,
    Minimize2, Pin, RefreshCw, ScanText, Scissors, Settings, Sparkles, Table2, WrapText, X,
  } from '@lucide/svelte';
  import { applyThemeClass, installErrorTelemetry, postHost } from '../../lib/ipc';
  import Button from '../../lib/ui/Button.svelte';

  interface OcrBox { x0: number; y0: number; x1: number; y1: number; text: string; line_idx: number; conf: number; }
  interface OcrBoot {
    theme?: string; text?: string; raw_text?: string; tsv_text?: string; boxes?: OcrBox[];
    image_path?: string; image_url?: string; lang_tag?: string; lang_note?: string;
    src_dims?: [number, number]; proc_dims?: [number, number]; elapsed_ms?: number; ppocr_installed?: boolean;
  }

  const initialBoot = (window.__TOMOYO_OCR_DATA__ ?? {}) as OcrBoot;
  let boot = $state<OcrBoot>({ ...initialBoot });

  let text = $state(initialBoot.text || '');
  let showingRaw = $state(false), actualZoom = $state(false), pinnedTop = $state(false);
  let imgLoaded = $state(false), imgError = $state(false), engineBusy = $state(false), showBoxes = $state(true);
  let activeBoxIdx = $state<number | null>(null), hoveredBoxIdx = $state<number | null>(null);
  let natDims = $state<[number, number]>([0, 0]);
  let toast = $state(initialBoot.text ? '已加载最近一次 OCR 识别结果' : '正在通过插件 RPC 加载最近一次 OCR 结果…');
  let taEl: HTMLTextAreaElement | undefined = $state();

  let boxes = $derived(Array.isArray(boot.boxes) ? boot.boxes : []);
  let svgW = $derived(boot.src_dims?.[0] || natDims[0]);
  let svgH = $derived(boot.src_dims?.[1] || natDims[1]);
  let hasTsvTable = $derived(Boolean(boot.tsv_text?.includes('\t') || / {2,}/.test(text)));
  let previewIdx = $derived(hoveredBoxIdx ?? activeBoxIdx);
  let previewBox = $derived(previewIdx !== null ? boxes[previewIdx] ?? null : null);

  function applyBootResult(data: OcrBoot, nextToast: string) {
    boot = { ...boot, ...data };
    imgError = false;
    showingRaw = false;
    activeBoxIdx = null;
    hoveredBoxIdx = null;
    text = data.text || '';
    toast = nextToast;
  }

  async function hydrateFromPlugin(fallbackImg = '') {
    if (!window.tomoyo?.callPlugin) return;
    const raw = String(fallbackImg || '').trim();
    if (raw.startsWith('recognize:')) {
      const imgPath = raw.slice('recognize:'.length).trim();
      engineBusy = true;
      toast = '正在离线高速识图…';
      try {
        const res = await window.tomoyo.callPlugin<OcrBoot>('re_recognize', { image_path: imgPath });
        if (res && typeof res === 'object') {
          imgLoaded = false;
          applyBootResult(res, res.text ? `✓ ${res.lang_tag || 'OCR'} 识别完成（${res.elapsed_ms || 0} ms）` : '未在截图中识别到可读文本');
        }
      } catch (err) {
        toast = `离线识图失败：${String(err)}`;
      } finally {
        engineBusy = false;
      }
      return;
    }
    try {
      const data = await window.tomoyo.callPlugin<OcrBoot>('get_last_ocr', { image_path: raw });
      if (data && typeof data === 'object') {
        imgLoaded = false;
        applyBootResult(data, data.text ? '已加载最近一次 OCR 识别结果' : '暂无最近一次 OCR 识别记录');
      }
    } catch (err) {
      toast = `加载 OCR 结果失败：${String(err)}`;
    }
  }

  async function installPpocr() {
    if (!window.tomoyo?.callPlugin || engineBusy) return;
    engineBusy = true;
    toast = '正在下载离线 PP-OCRv4 模型包（约 16 MB）…';
    try {
      await window.tomoyo.callPlugin('install_ppocr_models', {});
      boot = { ...boot, ppocr_installed: true };
      if (boot.image_path) {
        const res = await window.tomoyo.callPlugin<OcrBoot>('re_recognize', { image_path: boot.image_path, engine: 'ppocr' });
        if (res && typeof res === 'object') applyBootResult(res, '✓ 已安装 PP-OCRv4 高精度引擎并重新识别');
      } else {
        toast = '✓ 已安装 PP-OCRv4 高精度引擎';
      }
    } catch (err) {
      toast = `安装 PP-OCRv4 失败：${String(err)}`;
    } finally {
      engineBusy = false;
    }
  }

  async function reRecognizeWith(eng: 'ppocr' | 'winrt') {
    if (!window.tomoyo?.callPlugin || !boot.image_path || engineBusy) return;
    engineBusy = true;
    toast = `正在使用 ${eng === 'ppocr' ? 'PP-OCRv4' : 'WinRT'} 重新识别…`;
    try {
      const res = await window.tomoyo.callPlugin<OcrBoot>('re_recognize', { image_path: boot.image_path, engine: eng });
      if (res && typeof res === 'object') applyBootResult(res, `✓ 已切换 ${res.lang_tag || eng} 重识（${res.elapsed_ms || 0} ms）`);
    } catch (err) {
      toast = `切换引擎重识失败：${String(err)}`;
    } finally {
      engineBusy = false;
    }
  }

  let dimsLabel = $derived.by(() => {
    const s = boot.src_dims || [0, 0];
    const p = boot.proc_dims || s;
    return s[0] !== p[0] || s[1] !== p[1] ? `${s[0]}×${s[1]} → ${p[0]}×${p[1]}` : `${s[0]}×${s[1]}`;
  });
  let lineCount = $derived(text ? text.split(/\r?\n/).filter((l) => l.trim().length > 0).length : 0);
  let imgName = $derived((boot.image_path || '').split(/[\\/]/).pop() || '原图对照');

  function copyAll() {
    postHost({ cmd: 'copy_text', text });
    toast = `✓ 已复制全部 ${text.length} 字`;
  }

  function copySelection() {
    const sel = taEl ? text.substring(taEl.selectionStart, taEl.selectionEnd) : '';
    if (!sel) { toast = '请先在右侧文本框划选内容'; return; }
    postHost({ cmd: 'copy_text', text: sel });
    toast = `✓ 已复制选中（${sel.length} 字）`;
  }

  function copyTsv() {
    const out = boot.tsv_text || text.split(/\r?\n/).map((l) => l.trim().replace(/ {2,}/g, '\t')).join('\r\n');
    if (!out.trim()) { toast = '当前没有可复制的表格内容'; return; }
    postHost({ cmd: 'copy_text', text: out });
    toast = '✓ 已复制为表格 TSV（可直接粘贴进 Excel / 飞书分列）';
  }

  function copyBox(b: OcrBox) {
    postHost({ cmd: 'copy_text', text: b.text });
    toast = `✓ 已复制选中区块「${b.text.slice(0, 24)}」`;
  }

  function focusBox(i: number, copyNow = false) {
    const b = boxes[i];
    if (!b) return;
    activeBoxIdx = i;
    if (copyNow) { copyBox(b); return; }
    if (!taEl) return;
    const lines = text.split('\n');
    let idx = Math.max(0, Math.min(b.line_idx, lines.length - 1));
    let start = 0;
    let end = 0;
    if (lines[idx]?.includes(b.text.trim())) {
      for (let k = 0; k < idx; k++) start += lines[k]!.length + 1;
      end = start + lines[idx]!.replace(/\r$/, '').length;
    } else {
      const pos = text.indexOf(b.text.trim());
      if (pos >= 0) {
        start = pos;
        end = pos + b.text.trim().length;
        idx = text.slice(0, pos).split('\n').length - 1;
      } else {
        for (let k = 0; k < idx; k++) start += lines[k]!.length + 1;
        end = start + (lines[idx] ?? '').replace(/\r$/, '').length;
      }
    }
    taEl.focus();
    taEl.setSelectionRange(start, end);
    const lh = parseFloat(getComputedStyle(taEl).lineHeight) || 23;
    taEl.scrollTop = Math.max(0, idx * lh - taEl.clientHeight * 0.35);
    toast = `定位第 ${idx + 1} 行：${b.text.slice(0, 28)} (${Math.round(b.conf * 100)}%)`;
  }

  function mergeSingleLine() {
    text = text.split(/\r?\n/).map((s) => s.trim()).filter(Boolean).join(' ');
    toast = '已合并为单行';
  }

  function stripBlankLines() {
    text = text.split(/\r?\n/).map((s) => s.trimEnd()).filter((s) => s.trim().length > 0).join('\n');
    toast = '已清理空白行';
  }

  function toggleRaw() {
    showingRaw = !showingRaw;
    text = showingRaw ? (boot.raw_text || boot.text || '') : (boot.text || '');
  }

  function translateText() {
    const sel = taEl ? text.substring(taEl.selectionStart, taEl.selectionEnd).trim() : '';
    const target = sel || text.trim();
    if (!target) { toast = '当前没有可翻译的文本'; return; }
    postHost({ cmd: 'open_plugin_ui', plugin_id: 'dev.tomoyo.translate', query: target });
    toast = `已发送 ${target.length} 字到 Tomoyo 多源翻译`;
  }

  function polishWithAi() {
    const sel = taEl ? text.substring(taEl.selectionStart, taEl.selectionEnd).trim() : '';
    const target = (sel || text.trim()).slice(0, 5500);
    if (!target) { toast = '当前没有可发送给 AI 的文本'; return; }
    postHost({ cmd: 'open_plugin_ui', plugin_id: 'dev.tomoyo.ai', query: `polish:\n${target}` });
    toast = `已发送 ${target.length} 字到 Tomoyo 本地 AI 精校`;
  }

  function togglePin() {
    pinnedTop = !pinnedTop;
    postHost({ cmd: 'toggle_pin_topmost' });
  }

  function onImgLoad(e: Event) {
    const el = e.currentTarget as HTMLImageElement;
    imgLoaded = true;
    imgError = false;
    if (el.naturalWidth > 0 && el.naturalHeight > 0) natDims = [el.naturalWidth, el.naturalHeight];
  }

  onMount(() => {
    installErrorTelemetry('ocr_viewer');
    applyThemeClass(window.tomoyo?.theme || boot.theme || 'dark');
    if (window.tomoyo?.callPlugin) {
      void hydrateFromPlugin(window.tomoyo.initialQuery || boot.image_path || '');
      window.tomoyo.onEnter?.((action) => { if (action?.payload) void hydrateFromPlugin(action.payload); });
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 'c') { e.preventDefault(); copyAll(); }
      else if (e.ctrlKey && e.shiftKey && e.key.toLowerCase() === 't') { e.preventDefault(); togglePin(); }
      else if (e.key === 'Escape' && !e.defaultPrevented) postHost({ cmd: 'close' });
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });
</script>

<div class="wb-shell">
  <header class="wb-head">
    <div class="ocr-meta">
      <strong>OCR 审校与编辑</strong>
      <span class="t-pill">{boot.lang_tag || 'WinRT'}</span>
      <span class="t-pill">{dimsLabel}</span>
      <span class="t-pill">{boot.elapsed_ms || 0} ms</span>
      <span class="t-pill">{lineCount} 行 · {text.length} 字</span>
    </div>
    <div class="ocr-acts">
      <Button variant="primary" size="sm" onclick={copyAll}><Copy size={13} />复制全文</Button>
      <Button variant="secondary" size="sm" onclick={copySelection}><Scissors size={13} />复制选中</Button>
      <Button variant={hasTsvTable ? 'secondary' : 'ghost'} size="sm" onclick={copyTsv}><Table2 size={13} />复制表格</Button>
      <Button variant="secondary" size="sm" onclick={translateText}><Languages size={13} />一键翻译</Button>
      <Button variant="secondary" size="sm" onclick={polishWithAi}><Sparkles size={13} />AI 精校</Button>
      <Button variant="ghost" size="sm" onclick={mergeSingleLine}><WrapText size={13} />合并单行</Button>
      <Button variant="ghost" size="sm" onclick={stripBlankLines}><ListX size={13} />去空行</Button>
      <Button variant="ghost" size="sm" active={showingRaw} onclick={toggleRaw}><FileCode2 size={13} />{showingRaw ? '清洗文本' : '原始输出'}</Button>
      {#if !boot.ppocr_installed}
        <Button variant="secondary" size="sm" disabled={engineBusy} onclick={installPpocr}><Download size={13} />{engineBusy ? '下载模型中…' : '安装高精度引擎'}</Button>
      {:else}
        {@const nextEng = boot.lang_tag === 'PP-OCRv4' ? 'winrt' : 'ppocr'}
        <Button variant="ghost" size="sm" disabled={engineBusy || !boot.image_path} onclick={() => reRecognizeWith(nextEng)}>
          <RefreshCw size={13} />{engineBusy ? '重识中…' : nextEng === 'winrt' ? '切 WinRT 重识' : '切 PP-OCRv4 重识'}
        </Button>
      {/if}
      <Button variant="icon" size="sm" disabled={!boot.image_path} title="打开原图" onclick={() => boot.image_path && postHost({ cmd: 'open_path', path: boot.image_path })}><ExternalLink size={14} /></Button>
      <Button variant="icon" size="sm" title="OCR 插件设置" onclick={() => postHost({ cmd: 'open_settings', target: 'plugins:dev.tomoyo.ocr' })}><Settings size={14} /></Button>
      <Button variant="icon" size="sm" active={pinnedTop} title="置顶" onclick={togglePin}><Pin size={14} /></Button>
      <Button variant="icon" size="sm" title="关闭" onclick={() => postHost({ cmd: 'close' })}><X size={14} /></Button>
    </div>
  </header>

  <div class="ocr-work">
    <section class="pane-img">
      <div class="pane-bar">
        <span class="img-name">{imgName}</span>
        <div class="pane-tools">
          {#if boxes.length > 0}
            <Button variant="ghost" size="sm" active={showBoxes} onclick={() => (showBoxes = !showBoxes)}>
              <ScanText size={13} />框选 ({boxes.length})
            </Button>
          {/if}
          <Button variant="ghost" size="sm" onclick={() => (actualZoom = !actualZoom)}>
            {#if actualZoom}<Minimize2 size={13} />适应窗口{:else}<Maximize2 size={13} />100% 原图{/if}
          </Button>
        </div>
      </div>
      <div
        role="button" tabindex="0" aria-label={actualZoom ? '适应窗口' : '放大至 100% 原图'}
        class="stage {actualZoom ? 'is-actual' : ''}"
        onclick={() => (actualZoom = !actualZoom)}
        onkeydown={(e) => { if (e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); actualZoom = !actualZoom; } }}
      >
        {#if boot.image_url}
          <div class="img-wrap">
            <img src={boot.image_url} alt="OCR Source" style:display={imgLoaded ? 'block' : 'none'} onload={onImgLoad} onerror={() => { imgLoaded = false; imgError = true; }} />
            {#if imgLoaded && showBoxes && boxes.length > 0 && svgW > 0 && svgH > 0}
              <svg class="ocr-svg" viewBox={`0 0 ${svgW} ${svgH}`} preserveAspectRatio="xMidYMid meet">
                {#each boxes as b, i}
                  <rect
                    role="button" tabindex="0" aria-label={b.text}
                    x={b.x0} y={b.y0} width={Math.max(1, b.x1 - b.x0)} height={Math.max(1, b.y1 - b.y0)}
                    class="ocr-box {activeBoxIdx === i ? 'is-active' : ''} {hoveredBoxIdx === i ? 'is-hover' : ''}"
                    vector-effect="non-scaling-stroke"
                    onclick={(e) => { e.stopPropagation(); focusBox(i, e.ctrlKey || e.metaKey); }}
                    ondblclick={(e) => { e.stopPropagation(); copyBox(b); }}
                    onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); focusBox(i, e.ctrlKey || e.metaKey); } }}
                    onmouseenter={() => (hoveredBoxIdx = i)}
                    onmouseleave={() => (hoveredBoxIdx = null)}
                  ><title>{b.text} ({Math.round(b.conf * 100)}% · 双击复制)</title></rect>
                {/each}
              </svg>
            {/if}
          </div>
        {/if}
        {#if !imgLoaded}
          <span class="t-desc">{engineBusy ? '正在离线高速识图…' : imgError ? '原图预览加载失败' : '原图未加载'}</span>
        {/if}
      </div>
      {#if previewBox}
        <div class="box-strip">
          <span class="t-pill">L{previewBox.line_idx + 1} · {Math.round(previewBox.conf * 100)}%</span>
          <span class="box-txt" title={previewBox.text}>{previewBox.text}</span>
          <Button variant="ghost" size="sm" onclick={() => previewBox && copyBox(previewBox)}>复制此框</Button>
        </div>
      {/if}
    </section>

    <section class="pane-txt">
      <div class="pane-bar">
        <span>识别文本（可直接修改、划选、复制）</span>
        <span class="t-pill">{showingRaw ? '原始输出' : '智能清洗'}</span>
      </div>
      {#if boot.lang_note}<div class="warn-bar">⚠ {boot.lang_note}</div>{/if}
      <textarea bind:this={taEl} bind:value={text} spellcheck="false"></textarea>
    </section>
  </div>

  <footer class="wb-foot">
    <span class="wb-foot-toast">{toast}</span>
    <span>单击框定位行 · 双击框速抄 · Ctrl+Shift+C 全文 · Esc 释放</span>
  </footer>
</div>

<style>
  .ocr-meta, .ocr-acts, .pane-tools { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .ocr-work { flex: 1; display: flex; min-height: 0; overflow: hidden; }
  .pane-img { width: 46%; display: flex; flex-direction: column; border-right: 1px solid var(--border); background: var(--img-stage); min-width: 0; }
  .pane-txt { flex: 1; display: flex; flex-direction: column; background: var(--surface); min-width: 0; }
  .pane-bar {
    height: 36px; padding: 0 12px; display: flex; align-items: center; justify-content: space-between;
    background: var(--sidebar); border-bottom: 1px solid var(--border); font-size: 12px; color: var(--muted); gap: 8px;
  }
  .img-name, .box-txt { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .stage {
    flex: 1; min-height: 0; overflow: auto; container-type: size;
    display: flex; align-items: center; justify-content: center; padding: 14px; cursor: zoom-in;
  }
  .stage.is-actual { align-items: flex-start; justify-content: flex-start; cursor: zoom-out; }
  .img-wrap { position: relative; display: inline-block; line-height: 0; border-radius: 6px; box-shadow: var(--shadow-pop); }
  .stage:not(.is-actual) .img-wrap img { display: block; width: auto; height: auto; max-width: calc(100cqw - 28px); max-height: calc(100cqh - 28px); border-radius: 6px; }
  .stage.is-actual .img-wrap img { display: block; width: auto; height: auto; max-width: none; max-height: none; border-radius: 6px; }
  .ocr-svg { position: absolute; inset: 0; width: 100%; height: 100%; border-radius: 6px; overflow: visible; }
  .ocr-box { fill: rgba(59, 130, 246, 0.08); stroke: rgba(59, 130, 246, 0.45); stroke-width: 1.5px; cursor: pointer; transition: fill 0.1s ease, stroke 0.1s ease; }
  .ocr-box.is-hover { fill: rgba(59, 130, 246, 0.18); stroke: var(--accent); stroke-width: 2px; }
  .ocr-box.is-active { fill: rgba(16, 185, 129, 0.22); stroke: var(--ok); stroke-width: 2.2px; }
  .box-strip {
    height: 34px; padding: 0 10px; display: flex; align-items: center; gap: 8px;
    background: var(--sidebar); border-top: 1px solid var(--border); font-size: 12px; color: var(--text);
  }
  .box-txt { flex: 1; min-width: 0; font-family: var(--font-mono); font-size: 11.5px; }
  .warn-bar { margin: 10px 12px 0; padding: 8px 11px; border-radius: 8px; background: var(--warn-soft); border: 1px solid var(--warn); color: var(--warn); font-size: 12px; }
  .pane-txt textarea {
    flex: 1; width: 100%; border: 0; outline: none; resize: none; padding: 14px 16px;
    background: transparent; color: var(--text); font-family: var(--font-ui); font-size: 13.5px; line-height: 1.7;
  }
</style>
