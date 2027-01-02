import { beforeEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import flowsRs from '../../crates/tomoyo-core/src/flows.rs?raw';
import SettingsApp from '../src/apps/settings/SettingsApp.svelte';
import {
  FLOW_SCENARIO_TEMPLATES,
  STEP_META,
  VALID_FLOW_STEP_KINDS,
  appendFlowFromTemplate,
  instantiateFlowTemplate,
} from '../src/lib/flow_templates';
import type { SyncDiffPreview, WorkflowDef } from '../src/lib/types';

function parseRustFlowStepKinds(src: string): Set<string> {
  const block = src.match(/pub enum FlowStepKind\s*\{([\s\S]*?)\r?\n\}/);
  if (!block) throw new Error('Could not locate FlowStepKind in flows.rs');
  const out = new Set<string>();
  for (const line of block[1].split(/\r?\n/)) {
    const m = line.match(/^\s+([A-Z][A-Za-z0-9]*)\b/);
    if (m) out.add(m[1].replace(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase());
  }
  return out;
}

function setupMockWebView() {
  const posted: Array<Record<string, unknown>> = [];
  const listeners: Array<(ev: { data: unknown }) => void> = [];
  window.chrome = {
    webview: {
      postMessage: (raw: string) => {
        const parsed = JSON.parse(raw) as Record<string, unknown>;
        posted.push(parsed);
        if (parsed.cmd === 'report_js_error') {
          throw new Error(`Reported JS error: ${String(parsed.message)}`);
        }
      },
      addEventListener: (_type, fn) => { listeners.push(fn); },
      removeEventListener: (_type, fn) => {
        const idx = listeners.indexOf(fn);
        if (idx >= 0) listeners.splice(idx, 1);
      },
    },
  };
  return {
    posted,
    emit: (data: Record<string, unknown>) => listeners.forEach((fn) => fn({ data })),
  };
}

describe('Stage 4A & 4B: 1-Click Workflow Scenario Templates + Multi-Device Sync Diff & Rollback', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="app"></div>';
    document.body.className = '';
  });

  it('all 6 workflow templates match Rust FlowStepKind 1:1 and resolve ID/keyword collisions', () => {
    const rustKinds = parseRustFlowStepKinds(flowsRs);
    expect(new Set(VALID_FLOW_STEP_KINDS)).toEqual(rustKinds);
    expect(new Set(STEP_META.map((m) => m.value))).toEqual(rustKinds);
    expect(FLOW_SCENARIO_TEMPLATES).toHaveLength(10);

    for (const lang of ['zh', 'en'] as const) {
      let list: WorkflowDef[] = [];
      for (const tpl of FLOW_SCENARIO_TEMPLATES) {
        const flow = instantiateFlowTemplate(tpl.id, list, lang)!;
        expect(flow).not.toBeNull();
        expect(flow.id.length).toBeGreaterThan(0);
        expect(flow.id.length).toBeLessThanOrEqual(36);
        expect(flow.keyword.length).toBeGreaterThan(0);
        expect(flow.keyword.length).toBeLessThanOrEqual(24);
        if (tpl.id === 'tpl_shot_ocr_zh') {
          expect(flow.steps).toEqual([{ kind: 'capture_translate', value: '' }]);
        } else {
          expect(flow.steps.length).toBeGreaterThanOrEqual(2);
        }
        expect(flow.steps.length).toBeLessThanOrEqual(12);
        for (const s of flow.steps) {
          expect(rustKinds.has(s.kind)).toBe(true);
        }
        list = appendFlowFromTemplate(tpl.id, list, lang);
      }
      expect(list).toHaveLength(10);

      // Re-adding an already added template generates a unique non-colliding ID and keyword
      const dupList = appendFlowFromTemplate('tpl_clip_md_link', list, lang);
      expect(dupList).toHaveLength(11);
      const added = dupList[10]!;
      expect(added.id).toBe('tpl_clip_md_link_2');
      expect(added.keyword).toBe('mdlink2');
      expect(added.steps.some((s) => s.kind === 'template' && s.value?.includes('[Link]'))).toBe(true);
    }
  });

  it('persists 1-click workflow templates via save_flows and drives preview_sync + restore_sync_snapshot IPC', () => {
    const wv = setupMockWebView();
    window.__TOMOYO_SETTINGS_INIT__ = {
      version: '4.0.1',
      platform: 'linux',
      autostart: false,
      sync_dir: '/home/user/Sync/Tomoyo',
      config: { language: 'zh', hotkey: 'Alt+Space', theme: 'light' },
      plugins: [],
      flows: [],
      flows_path: '/home/user/Sync/Tomoyo/flows.toml',
      running_apps: [],
      secrets_status: { deepl: false, openai: false },
      config_path: '/home/user/Sync/Tomoyo/config.toml',
      plugins_dir: '/home/user/.local/share/tomoyo/plugins',
      logs_dir: '/home/user/.local/share/tomoyo/logs',
    };

    const app = mount(SettingsApp, { target: document.getElementById('app')! });
    flushSync();

    // 1) Stage 4B: GeneralTab Sync Diff Preview & Bounded Snapshot Rollback
    const toggleSyncBtn = document.querySelector<HTMLButtonElement>('button[data-toggle-sync-preview]')!;
    expect(toggleSyncBtn).not.toBeNull();
    expect(toggleSyncBtn.textContent).toContain('预览同步差异 / 快照回退');
    toggleSyncBtn.click();
    flushSync();
    expect(wv.posted.some((m) => m.cmd === 'preview_sync')).toBe(true);

    const previewPayload: SyncDiffPreview = {
      sync_dir: '/home/user/Sync/Tomoyo',
      remote_exists: true,
      remote_modified_unix: 1700000500,
      in_sync: false,
      changed_sections: [
        { id: 'hotkeys', title: '主热键与远控避让', summary: '本机 Alt+Space (zh) ↔ 同步目录 Ctrl+Space (zh)' },
        { id: 'appearance', title: '外观与字体', summary: '主题 light ↔ midnight · 宽度 840px ↔ 900px' },
      ],
      snapshots: [
        { id: 'config-1700000002000.toml', created_at_unix: 1700000002, size_bytes: 2048 },
        { id: 'config-1700000001000.toml', created_at_unix: 1700000001, size_bytes: 1980 },
      ],
    };
    wv.emit({ event: 'sync_preview_ready', ok: true, preview: previewPayload });
    flushSync();

    const panel = document.querySelector('[data-sync-preview-panel]')!;
    expect(panel).not.toBeNull();
    expect(panel.textContent).toContain('2 个分区存在差异');
    expect(panel.textContent).toContain('主热键与远控避让');
    expect(panel.textContent).toContain('外观与字体');
    expect(panel.textContent).toContain('config-1700000001000.toml');

    document.querySelector<HTMLButtonElement>('button[data-restore-snapshot="config-1700000001000.toml"]')?.click();
    flushSync();
    expect(wv.posted.some((m) => m.cmd === 'restore_sync_snapshot' && m.snapshot_id === 'config-1700000001000.toml')).toBe(true);

    wv.emit({
      event: 'sync_snapshot_restored',
      ok: true,
      snapshot_id: 'config-1700000001000.toml',
      config: { ...hydrateCfgFromPosted(), language: 'zh', hotkey: 'Ctrl+Space', theme: 'midnight' },
      snapshots: previewPayload.snapshots,
      message: '已从快照 config-1700000001000.toml 回退并实时生效',
    });
    flushSync();
    expect(document.body.classList.contains('theme-midnight')).toBe(true);
    expect(document.getElementById('toast')?.textContent).toContain('config-1700000001000.toml');

    // 2) Stage 4A: FlowsTab One-Click Workflow Scenario Templates
    document.querySelector<HTMLButtonElement>('button[data-tab="flows"]')?.click();
    flushSync();
    const tplCard = document.querySelector('[data-flow-templates]')!;
    expect(tplCard).not.toBeNull();
    expect(tplCard.textContent).toContain('一键场景模板（免手工拼装）');

    const addMdBtn = document.querySelector<HTMLButtonElement>('button[data-add-flow-tpl="tpl_clip_md_link"]')!;
    addMdBtn.click();
    flushSync();
    addMdBtn.click();
    flushSync();

    const flowSaves = wv.posted.filter((m) => m.cmd === 'save_flows');
    expect(flowSaves.length).toBe(2);
    const savedFlows = flowSaves[1]!.flows as WorkflowDef[];
    expect(savedFlows.map((f) => f.id)).toEqual(['tpl_clip_md_link', 'tpl_clip_md_link_2']);

    unmount(app);

    function hydrateCfgFromPosted() {
      return (window.__TOMOYO_SETTINGS_INIT__ as { config: Record<string, unknown> }).config;
    }
  });
});
