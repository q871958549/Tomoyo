<script lang="ts">
  import { Bug, Code2, FileSpreadsheet, Sigma, Sparkles, Table2 } from '@lucide/svelte';
  import Button from '../../lib/ui/Button.svelte';
  import { wbPick, type WorkbenchLang } from '../clipboard/workbenchUx';
  import type { OcrContentKind, OcrSmartAction } from './ocrStructured';

  interface Props {
    lang: WorkbenchLang;
    kind: OcrContentKind;
    hasText: boolean;
    onAction: (action: OcrSmartAction) => void;
  }

  let { lang, kind, hasText, onAction }: Props = $props();

  let badgeLabel = $derived(
    !hasText
      ? wbPick(lang, '结构化与 AI 诊断', 'Structured & AI')
      : kind === 'table'
        ? wbPick(lang, '智能识别：表格', 'Detected: Table')
        : kind === 'formula'
          ? wbPick(lang, '智能识别：公式', 'Detected: Formula')
          : kind === 'error_code'
            ? wbPick(lang, '智能识别：报错/代码', 'Detected: Error / Code')
            : wbPick(lang, '结构化导出', 'Structured Export'),
  );

  let orderedIds = $derived<OcrSmartAction[]>(
    kind === 'table'
      ? ['md-table', 'csv-table', 'latex', 'code-block', 'ai-diag']
      : kind === 'formula'
        ? ['latex', 'md-table', 'csv-table', 'code-block', 'ai-diag']
        : kind === 'error_code'
          ? ['ai-diag', 'code-block', 'md-table', 'csv-table', 'latex']
          : ['md-table', 'csv-table', 'latex', 'code-block', 'ai-diag'],
  );

  function isPrimary(id: OcrSmartAction): boolean {
    if (!hasText) return false;
    return (kind === 'table' && id === 'md-table')
      || (kind === 'formula' && id === 'latex')
      || (kind === 'error_code' && id === 'ai-diag');
  }
</script>

<div class="smart-bar" data-ocr-smart-bar data-ocr-kind={hasText ? kind : 'empty'}>
  <span class="smart-badge" class:is-hit={hasText && kind !== 'prose'} data-ocr-kind-badge>
    <Sparkles size={11} />{badgeLabel}
  </span>
  <div class="smart-chips">
    {#each orderedIds as id (id)}
      {#if id === 'md-table'}
        <Button
          variant={isPrimary(id) ? 'primary' : 'secondary'} size="sm" disabled={!hasText}
          title={wbPick(lang, '重建对齐 GFM Markdown 表格 (Ctrl+Shift+M)', 'Copy aligned GFM Markdown table (Ctrl+Shift+M)')}
          onclick={() => onAction('md-table')}
        >
          <Table2 size={12} /><span data-smart-act="md-table">{wbPick(lang, '复制 Markdown 表格', 'Markdown Table')}</span>
        </Button>
      {:else if id === 'csv-table'}
        <Button
          variant={hasText && kind === 'table' ? 'secondary' : 'ghost'} size="sm" disabled={!hasText}
          title={wbPick(lang, '复制 RFC-4180 CSV 表格数据', 'Copy RFC-4180 CSV table')}
          onclick={() => onAction('csv-table')}
        >
          <FileSpreadsheet size={12} /><span data-smart-act="csv-table">{wbPick(lang, '导出 CSV', 'Export CSV')}</span>
        </Button>
      {:else if id === 'latex'}
        <Button
          variant={isPrimary(id) ? 'primary' : 'ghost'} size="sm" disabled={!hasText}
          title={wbPick(lang, '归一化符号并复制 $$ LaTeX 公式块 (Ctrl+Shift+L)', 'Normalize & copy $$ LaTeX block (Ctrl+Shift+L)')}
          onclick={() => onAction('latex')}
        >
          <Sigma size={12} /><span data-smart-act="latex">{wbPick(lang, '复制 LaTeX 公式', 'Copy LaTeX')}</span>
        </Button>
      {:else if id === 'code-block'}
        <Button
          variant={hasText && kind === 'error_code' ? 'secondary' : 'ghost'} size="sm" disabled={!hasText}
          title={wbPick(lang, '自动识别语言并复制 Markdown 代码块', 'Format as language-tagged Markdown code block')}
          onclick={() => onAction('code-block')}
        >
          <Code2 size={12} /><span data-smart-act="code-block">{wbPick(lang, '复制代码块', 'Code Block')}</span>
        </Button>
      {:else if id === 'ai-diag'}
        <Button
          variant={isPrimary(id) ? 'primary' : 'ghost'} size="sm" disabled={!hasText}
          title={wbPick(lang, '复制报错堆栈并发送到本地 AI 诊断根因 (Ctrl+Shift+A)', 'Copy error & send to Official AI Diagnosis (Ctrl+Shift+A)')}
          onclick={() => onAction('ai-diag')}
        >
          <Bug size={12} /><span data-smart-act="ai-diag">{wbPick(lang, 'AI 诊断报错', 'AI Diagnose')}</span>
        </Button>
      {/if}
    {/each}
  </div>
</div>

<style>
  .smart-bar {
    padding: 6px 12px; display: flex; align-items: center; gap: 8px; flex-wrap: wrap;
    background: var(--sidebar); border-bottom: 1px solid var(--border);
  }
  .smart-badge {
    display: inline-flex; align-items: center; gap: 4px; padding: 2px 8px; border-radius: 999px;
    font-size: 11px; font-weight: 600; color: var(--muted); background: var(--surface); border: 1px solid var(--border);
    white-space: nowrap;
  }
  .smart-badge.is-hit { color: var(--accent); border-color: var(--accent); }
  .smart-chips { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; }
</style>
