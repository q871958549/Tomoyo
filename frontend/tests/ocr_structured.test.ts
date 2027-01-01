import { beforeEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import OcrApp from '../src/apps/ocr/OcrApp.svelte';
import type { OcrBox } from '../src/apps/ocr/ocrHelpers';
import {
  detectCodeLanguage,
  detectOcrContentKind,
  toCsvTable,
  toFencedCodeBlock,
  toLatexBlock,
  toMarkdownTable,
} from '../src/apps/ocr/ocrStructured';
import {
  FLOW_SCENARIO_TEMPLATES,
  VALID_FLOW_STEP_KINDS,
  instantiateFlowTemplate,
} from '../src/lib/flow_templates';
import { setupMockWebView } from './testHelpers';

describe('Direction 4: Structured OCR Reconstruction, Smart Actions & Error->AI Diagnosis Loop', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="app"></div>';
    document.body.className = '';
    window.__TOMOYO_OCR_DATA__ = undefined;
    window.tomoyo = undefined;
  });

  it('reconstructs spatial X/Y bounding boxes (including sparse cells & multi-word merges) into GFM Markdown & RFC-4180 CSV', () => {
    const boxes: OcrBox[] = [
      { x0: 12, y0: 10, x1: 68, y1: 28, text: 'Engine', line_idx: 0, conf: 0.99 },
      { x0: 150, y0: 11, x1: 215, y1: 28, text: 'Latency', line_idx: 0, conf: 0.98 },
      { x0: 290, y0: 10, x1: 356, y1: 28, text: 'Idle RAM', line_idx: 0, conf: 0.98 },
      // Row 1: sparse middle column omitted, col 3 has two close word boxes ("0" + "MB")
      { x0: 14, y0: 42, x1: 76, y1: 60, text: 'Tomoyo', line_idx: 1, conf: 0.97 },
      { x0: 292, y0: 43, x1: 304, y1: 60, text: '0', line_idx: 1, conf: 0.96 },
      { x0: 309, y0: 43, x1: 334, y1: 60, text: 'MB', line_idx: 1, conf: 0.96 },
      // Row 2: CSV/Markdown special chars (comma, double-quote, inner pipe)
      { x0: 13, y0: 74, x1: 92, y1: 92, text: 'Legacy, "App"', line_idx: 2, conf: 0.95 },
      { x0: 154, y0: 75, x1: 212, y1: 92, text: '420 | ms', line_idx: 2, conf: 0.95 },
      { x0: 291, y0: 74, x1: 352, y1: 92, text: '350 MB', line_idx: 2, conf: 0.95 },
    ];
    const joinedText = 'Engine  Latency  Idle RAM\nTomoyo  0 MB\nLegacy, "App"  420 | ms  350 MB';

    expect(detectOcrContentKind(joinedText, boxes)).toBe('table');
    expect(toMarkdownTable(joinedText, boxes)).toBe(
      [
        '| Engine | Latency | Idle RAM |',
        '| --- | --- | --- |',
        '| Tomoyo |  | 0 MB |',
        '| Legacy, "App" | 420 \\| ms | 350 MB |',
      ].join('\n'),
    );
    expect(toCsvTable(joinedText, boxes)).toBe(
      [
        'Engine,Latency,Idle RAM',
        'Tomoyo,,0 MB',
        '"Legacy, ""App""",420 | ms,350 MB',
      ].join('\r\n'),
    );
  });

  it('reconstructs multi-space, TSV, and pipe-delimited tables when spatial boxes are absent', () => {
    const wsTable = 'Metric    Linux Wayland    Windows 11\nCold Boot    12 ms    14 ms\nPackage    4.8 MB    5.1 MB';
    expect(detectOcrContentKind(wsTable)).toBe('table');
    expect(toMarkdownTable(wsTable)).toBe(
      [
        '| Metric | Linux Wayland | Windows 11 |',
        '| --- | --- | --- |',
        '| Cold Boot | 12 ms | 14 ms |',
        '| Package | 4.8 MB | 5.1 MB |',
      ].join('\n'),
    );

    const pipeInput = '| Col A | Col B |\n| --- | --- |\n| 1 | 2 |';
    expect(toMarkdownTable(pipeInput)).toBe('| Col A | Col B |\n| --- | --- |\n| 1 | 2 |');
  });

  it('normalizes OCR math operators, radicals, superscripts/subscripts, and Greek letters into LaTeX blocks', () => {
    const formula = 'αx² + β₁ ÷ 2 ± √(b² - 4×a×c) ≤ ∞, θ ≠ π ≈ 3.14';
    expect(detectOcrContentKind(formula)).toBe('formula');
    const latex = toLatexBlock(formula);
    expect(latex.startsWith('$$\n')).toBe(true);
    expect(latex.endsWith('\n$$')).toBe(true);
    expect(latex).toContain('\\alpha x^{2}');
    expect(latex).toContain('\\beta_{1}');
    expect(latex).toContain('\\div');
    expect(latex).toContain('\\pm');
    expect(latex).toContain('\\sqrt{b^{2} - 4 \\times a \\times c}');
    expect(latex).toContain('\\le \\infty');
    expect(latex).toContain('\\theta \\ne \\pi \\approx 3.14');

    // Multi-line equations join with LaTeX line break \\ and remain idempotent
    const multi = toLatexBlock('y ≥ √2\nΔΩ = ∑ xᵢ');
    expect(multi).toBe('$$\ny \\ge \\sqrt{2} \\\\\n\\Delta\\Omega = \\sum xᵢ\n$$');
    expect(toLatexBlock(latex)).toBe(latex);
  });

  it('classifies compiler/runtime stack traces, detects code language, and formats fenced Markdown code blocks', () => {
    const rustErr = `error[E0308]: mismatched types
  --> crates/tomoyo-core/src/engine.rs:42:9
   |
42 |         "bad"
   |         ^^^^^ expected usize, found &str`;
    expect(detectOcrContentKind(rustErr)).toBe('error_code');
    expect(detectCodeLanguage(rustErr)).toBe('rust');
    expect(toFencedCodeBlock(rustErr)).toBe(`\`\`\`rust\n${rustErr}\n\`\`\``);

    const pyErr = 'Traceback (most recent call last):\n  File "app.py", line 12, in <module>\nModuleNotFoundError: No module named \'onnx\'';
    expect(detectOcrContentKind(pyErr)).toBe('error_code');
    expect(detectCodeLanguage(pyErr)).toBe('python');

    const innerBackticks = 'const tpl = ```raw```;';
    expect(toFencedCodeBlock(innerBackticks, 'ts')).toBe('````ts\nconst tpl = ```raw```;\n````');

    expect(detectOcrContentKind('这是一段普通的中文识别说明文字，不包含公式、表格或报错堆栈。')).toBe('prose');
  });

  it('surfaces auto-detected smart pills & shortcuts (Ctrl+Shift+M / L / A) in OcrApp with 1:1 existing IPC commands', () => {
    const wv = setupMockWebView();
    const rustTrace = 'error[E0425]: cannot find value `ctx` in this scope\n --> src/main.rs:18:5';
    window.__TOMOYO_OCR_DATA__ = {
      theme: 'dark',
      language: 'zh',
      text: rustTrace,
      raw_text: rustTrace,
      lang_tag: 'PP-OCRv4',
      src_dims: [400, 120],
      elapsed_ms: 22,
    };

    const app = mount(OcrApp, { target: document.getElementById('app')! });
    flushSync();

    const bar = document.querySelector('[data-ocr-smart-bar]')!;
    expect(bar.getAttribute('data-ocr-kind')).toBe('error_code');
    expect(document.querySelector('[data-ocr-kind-badge]')?.textContent).toContain('智能识别：报错/代码');
    // Recommended chip for error_code is AI Diagnose placed first!
    const firstChip = bar.querySelector('[data-smart-act]');
    expect(firstChip?.getAttribute('data-smart-act')).toBe('ai-diag');

    // Ctrl+Shift+A copies fenced error snippet AND opens dev.tomoyo.ai in fix mode
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'A', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    flushSync();
    expect(wv.posted.some((m) => m.cmd === 'copy_text' && String(m.text).startsWith('```rust\n'))).toBe(true);
    expect(wv.posted.some((m) => m.cmd === 'open_plugin_ui' && m.plugin_id === 'dev.tomoyo.ai' && String(m.query).startsWith('fix:\n'))).toBe(true);

    // Editing textarea to a formula dynamically switches badge & primary action to LaTeX, and Ctrl+Shift+L copies LaTeX
    const ta = document.querySelector<HTMLTextAreaElement>('textarea')!;
    ta.value = 'α × β ± √(x² + 1) ≤ ∞';
    ta.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    expect(bar.getAttribute('data-ocr-kind')).toBe('formula');
    expect(bar.querySelector('[data-smart-act]')?.getAttribute('data-smart-act')).toBe('latex');

    wv.posted.length = 0;
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'L', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    flushSync();
    expect(wv.posted.some((m) => m.cmd === 'copy_text' && String(m.text).includes('\\alpha \\times \\beta'))).toBe(true);

    // Editing textarea to a table dynamically switches badge to Table, and Ctrl+Shift+M + Export CSV copy GFM & CSV
    ta.value = 'Host    Port    Status\n127.0.0.1    11434    Ready';
    ta.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    expect(bar.getAttribute('data-ocr-kind')).toBe('table');
    expect(bar.querySelector('[data-smart-act]')?.getAttribute('data-smart-act')).toBe('md-table');

    wv.posted.length = 0;
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'M', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    flushSync();
    expect(wv.posted.some((m) => m.cmd === 'copy_text' && String(m.text).includes('| Host | Port | Status |'))).toBe(true);

    wv.posted.length = 0;
    bar.querySelector<HTMLElement>('[data-smart-act="csv-table"]')?.closest('button')?.click();
    flushSync();
    expect(wv.posted.some((m) => m.cmd === 'copy_text' && m.text === 'Host,Port,Status\r\n127.0.0.1,11434,Ready')).toBe(true);

    unmount(app);
  });

  it('defines the 6th one-click workflow template (截图报错 → 提取代码并 AI 诊断) using valid FlowStep kinds', () => {
    const valid = new Set<string>(VALID_FLOW_STEP_KINDS);
    const tpl = FLOW_SCENARIO_TEMPLATES.find((t) => t.id === 'tpl_shot_err_diag');
    expect(tpl).toBeDefined();
    expect(tpl?.zhName).toBe('截图报错 → 提取代码并 AI 诊断');

    const zhFlow = instantiateFlowTemplate('tpl_shot_err_diag', [], 'zh')!;
    const enFlow = instantiateFlowTemplate('tpl_shot_err_diag', [], 'en')!;
    expect(zhFlow.keyword).toBe('errdiag');
    expect(zhFlow.steps.map((s) => s.kind)).toEqual(['capture_ocr', 'trim_lines', 'fill_query', 'toast']);
    expect(zhFlow.steps[2]?.value).toBe('ai diag {{text}}');
    for (const step of [...zhFlow.steps, ...enFlow.steps]) {
      expect(valid.has(step.kind)).toBe(true);
    }
  });
});
