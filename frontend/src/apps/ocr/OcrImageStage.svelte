<script lang="ts">
  import { Maximize2, Minimize2, ScanText } from '@lucide/svelte';
  import Button from '../../lib/ui/Button.svelte';
  import { wbPick, type WorkbenchLang } from '../clipboard/workbenchUx';
  import type { OcrBox } from './ocrHelpers';

  interface Props {
    lang: WorkbenchLang;
    imgName: string;
    imageUrl?: string;
    imgLoaded: boolean;
    imgError: boolean;
    engineBusy: boolean;
    actualZoom: boolean;
    showBoxes: boolean;
    boxes: OcrBox[];
    svgW: number;
    svgH: number;
    activeBoxIdx: number | null;
    hoveredBoxIdx: number | null;
    previewBox: OcrBox | null;
    onToggleBoxes: () => void;
    onToggleZoom: () => void;
    onImgLoad: (e: Event) => void;
    onImgError: () => void;
    onFocusBox: (idx: number, copyNow: boolean) => void;
    onCopyBox: (box: OcrBox) => void;
    onHoverBox: (idx: number | null) => void;
  }

  let {
    lang, imgName, imageUrl, imgLoaded, imgError, engineBusy, actualZoom, showBoxes,
    boxes, svgW, svgH, activeBoxIdx, hoveredBoxIdx, previewBox,
    onToggleBoxes, onToggleZoom, onImgLoad, onImgError, onFocusBox, onCopyBox, onHoverBox,
  }: Props = $props();
</script>

<section class="pane-img">
  <div class="pane-bar">
    <span class="img-name">{imgName}</span>
    <div class="pane-tools">
      {#if boxes.length > 0}
        <Button variant="ghost" size="sm" active={showBoxes} onclick={onToggleBoxes}>
          <ScanText size={13} />{wbPick(lang, '框选', 'Boxes')} ({boxes.length})
        </Button>
      {/if}
      {#if imgLoaded}
        <Button variant="ghost" size="sm" onclick={onToggleZoom}>
          {#if actualZoom}<Minimize2 size={13} />{wbPick(lang, '适应窗口', 'Fit')}{:else}<Maximize2 size={13} />100%{/if}
        </Button>
      {/if}
    </div>
  </div>
  <div
    role="button" tabindex="0" aria-label={actualZoom ? wbPick(lang, '适应窗口', 'Fit window') : wbPick(lang, '放大至 100% 原图', 'Zoom 100%')}
    class="stage {actualZoom ? 'is-actual' : ''}"
    onclick={() => { if (imgLoaded) onToggleZoom(); }}
    onkeydown={(e) => { if (imgLoaded && e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); onToggleZoom(); } }}
  >
    {#if imageUrl}
      <div class="img-wrap">
        <img src={imageUrl} alt="OCR Source" style:display={imgLoaded ? 'block' : 'none'} onload={onImgLoad} onerror={onImgError} />
        {#if imgLoaded && showBoxes && boxes.length > 0 && svgW > 0 && svgH > 0}
          <svg class="ocr-svg" viewBox={`0 0 ${svgW} ${svgH}`} preserveAspectRatio="xMidYMid meet">
            {#each boxes as b, i}
              <rect
                role="button" tabindex="0" aria-label={b.text}
                x={b.x0} y={b.y0} width={Math.max(1, b.x1 - b.x0)} height={Math.max(1, b.y1 - b.y0)}
                class="ocr-box {activeBoxIdx === i ? 'is-active' : ''} {hoveredBoxIdx === i ? 'is-hover' : ''}"
                vector-effect="non-scaling-stroke"
                onclick={(e) => { e.stopPropagation(); onFocusBox(i, e.ctrlKey || e.metaKey); }}
                ondblclick={(e) => { e.stopPropagation(); onCopyBox(b); }}
                onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); onFocusBox(i, e.ctrlKey || e.metaKey); } }}
                onmouseenter={() => onHoverBox(i)}
                onmouseleave={() => onHoverBox(null)}
              ><title>{b.text} ({Math.round(b.conf * 100)}%)</title></rect>
            {/each}
          </svg>
        {/if}
      </div>
    {/if}
    {#if !imgLoaded}
      <span class="wb-empty" data-wb-empty="ocr-image">
        {engineBusy
          ? wbPick(lang, '正在识别图片中的文字…', 'Recognizing text from image…')
          : imgError
            ? wbPick(lang, '图片无法预览，右侧文字仍可直接编辑。', 'Image preview unavailable — text remains editable.')
            : wbPick(lang, '截图识字后将在此显示原图与文字框对照。', 'Captured image and detected text boxes will appear here.')}
      </span>
    {/if}
  </div>
  {#if previewBox}
    <div class="box-strip">
      <span class="t-pill">L{previewBox.line_idx + 1} · {Math.round(previewBox.conf * 100)}%</span>
      <span class="box-txt" title={previewBox.text}>{previewBox.text}</span>
      <Button variant="ghost" size="sm" onclick={() => onCopyBox(previewBox)}>{wbPick(lang, '复制此框', 'Copy box')}</Button>
    </div>
  {/if}
</section>

<style>
  .pane-img { width: 46%; display: flex; flex-direction: column; border-right: 1px solid var(--border); background: var(--img-stage); min-width: 0; }
  .pane-bar {
    height: 36px; padding: 0 12px; display: flex; align-items: center; justify-content: space-between;
    background: var(--sidebar); border-bottom: 1px solid var(--border); font-size: 12px; color: var(--muted); gap: 8px;
  }
  .pane-tools { display: flex; align-items: center; gap: 6px; }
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
</style>
