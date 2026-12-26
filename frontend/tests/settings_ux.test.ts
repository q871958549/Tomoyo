import { beforeEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import SettingsApp from '../src/apps/settings/SettingsApp.svelte';
import {
  collectUnifiedPluginHotkeys,
  normalizeCaptureToolKey,
  pluginHotkeySlotKey,
  resetPluginHotkeyOverride,
  resolvePluginHotkey,
  setPluginHotkeyOverride,
} from '../src/lib/hotkeys';
import {
  SETTINGS_SEARCH_INDEX,
  formatSearchHitPath,
  searchSettingsEntries,
} from '../src/lib/settings_search';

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

describe('Settings UX P0 + P1: global instant search, unified hotkey hub & progressive disclosure', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="app"></div>';
    document.body.className = '';
  });

  it('indexes 35-45 settings across all 6 tabs and sub-tabs with bilingual keywords', () => {
    expect(SETTINGS_SEARCH_INDEX.length).toBeGreaterThanOrEqual(35);
    expect(SETTINGS_SEARCH_INDEX.length).toBeLessThanOrEqual(45);

    const tabs = new Set(SETTINGS_SEARCH_INDEX.map((e) => e.tab));
    expect([...tabs].sort()).toEqual(['core', 'flows', 'hotkeys', 'plugins', 'search', 'system']);

    const subs = new Set(SETTINGS_SEARCH_INDEX.map((e) => `${e.tab}:${e.sub || ''}`));
    for (const expected of [
      'core:general', 'core:appearance',
      'search:indexing', 'search:web',
      'hotkeys:',
      'flows:flows', 'flows:snippets', 'flows:mcp',
      'plugins:installed', 'plugins:store',
      'system:updates', 'system:logs',
    ]) {
      expect(subs.has(expected)).toBe(true);
    }

    const cases: Array<[string, string, string?]> = [
      ['RustDesk', 'hotkeys', undefined],
      ['远控', 'hotkeys', undefined],
      ['避让', 'hotkeys', undefined],
      ['热键', 'hotkeys', undefined],
      ['快捷键', 'hotkeys', undefined],
      ['字体', 'core', 'appearance'],
      ['主题', 'core', 'appearance'],
      ['自启', 'core', 'general'],
      ['超级面板', 'core', 'general'],
      ['同步', 'core', 'general'],
      ['备份', 'core', 'general'],
      ['Everything', 'search', 'indexing'],
      ['过滤', 'search', 'indexing'],
      ['排除', 'search', 'indexing'],
      ['工作流', 'flows', 'flows'],
      ['短语', 'flows', 'snippets'],
      ['MCP', 'flows', 'mcp'],
      ['截图', 'hotkeys', undefined],
      ['剪贴板', 'plugins', 'installed'],
      ['翻译', 'plugins', 'installed'],
      ['插件', 'plugins', 'installed'],
      ['更新', 'system', 'updates'],
      ['日志', 'system', 'logs'],
    ];

    for (const [q, expectedTab, expectedSub] of cases) {
      const hits = searchSettingsEntries(q);
      expect(hits.length).toBeGreaterThan(0);
      expect(hits.some((h) => h.tab === expectedTab && (expectedSub === undefined || h.sub === expectedSub))).toBe(true);
    }

    expect(formatSearchHitPath({ tab: 'flows', sub: 'mcp' }, 'zh')).toContain('MCP');
    expect(formatSearchHitPath({ tab: 'core', sub: 'appearance' }, 'en')).toContain('Appearance');
  });

  it('resolves, overrides, clears, and resets unified plugin hotkeys and capture tool keys cleanly', () => {
    expect(pluginHotkeySlotKey('DEV.TOMOYO.CAPTURE', 'Region')).toBe('dev.tomoyo.capture:region');

    const hkDecl = { id: 'region', label: '全局区域截图', default_hotkey: 'Alt+S' };
    expect(resolvePluginHotkey({}, 'dev.tomoyo.capture', hkDecl)).toBe('Alt+S');
    expect(resolvePluginHotkey({ 'dev.tomoyo.capture:region': 'F1' }, 'dev.tomoyo.capture', hkDecl)).toBe('F1');
    // Explicit empty override disables a default-bound plugin shortcut instead of falling back
    expect(resolvePluginHotkey({ 'dev.tomoyo.capture:region': '' }, 'dev.tomoyo.capture', hkDecl)).toBe('');

    // Supports manifest.hotkeys with `default` field shape too
    expect(resolvePluginHotkey({}, 'dev.tomoyo.clipboard', { id: 'open_cb', label: 'Clipboard', default: 'Alt+C' })).toBe('Alt+C');

    let map = setPluginHotkeyOverride({ 'DEV.TOMOYO.CAPTURE:region': 'Alt+1' }, 'dev.tomoyo.capture', 'region', 'F1');
    expect(map).toEqual({ 'dev.tomoyo.capture:region': 'F1' });
    map = resetPluginHotkeyOverride(map, 'dev.tomoyo.capture', 'region');
    expect(map).toEqual({});

    const rows = collectUnifiedPluginHotkeys(
      [
        {
          id: 'dev.tomoyo.capture', name: '原生截图', runtime: 'STDIO', keywords: ['cap'], max_memory_mb: 48,
          declared_permissions: [], granted_permissions: [],
          declared_hotkeys: [
            { id: 'region', label: '区域截图', default_hotkey: 'Alt+S' },
            { id: 'pin_clipboard', label: '一键贴图', default_hotkey: 'F3' },
          ],
        },
        {
          id: 'dev.tomoyo.translate', name: '多源翻译', runtime: 'STDIO', keywords: ['tr'], max_memory_mb: 64,
          declared_permissions: [], granted_permissions: [],
          manifest: { hotkeys: [{ id: 'open_tr', label: '快捷翻译', default: 'Alt+T' }] },
        },
      ],
      {
        plugin_hotkeys: { 'dev.tomoyo.capture:region': 'F1' },
        disabled_plugins: ['dev.tomoyo.translate'],
      },
    );
    expect(rows).toHaveLength(3);
    expect(rows[0]).toMatchObject({ slotKey: 'dev.tomoyo.capture:region', activeSpec: 'F1', defaultSpec: 'Alt+S', overridden: true, pluginEnabled: true });
    expect(rows[1]).toMatchObject({ slotKey: 'dev.tomoyo.capture:pin_clipboard', activeSpec: 'F3', overridden: false });
    expect(rows[2]).toMatchObject({ slotKey: 'dev.tomoyo.translate:open_tr', activeSpec: 'Alt+T', pluginEnabled: false });

    expect(normalizeCaptureToolKey('r')).toBe('R');
    expect(normalizeCaptureToolKey('shift+c')).toBe('Shift+C');
    expect(normalizeCaptureToolKey('ctrl+alt+x')).toBe('Ctrl+Alt+X');
    expect(normalizeCaptureToolKey('Shift+')).toBeNull();
  });

  it('supports / and Ctrl+F instant jump, unified hotkey editing, Linux plain copy, and folded <details>', () => {
    const wv = setupMockWebView();
    window.__TOMOYO_SETTINGS_INIT__ = {
      version: '4.0.0',
      platform: 'linux',
      autostart: false,
      config: {
        language: 'zh',
        hotkey: 'Alt+Space',
        hotkey_local_toggle: 'Ctrl+Alt+Space',
        hotkey_excluded_apps: ['rustdesk'],
        theme: 'light',
        hibernate_delay_secs: 15,
        auto_preview: true,
        show_filter_bar: true,
        super_panel: { enabled: true, hotkey: 'Alt+Q', trigger_mode: 'right_hold', hold_ms: 320, auto_translate_selection: true, excluded_apps: [] },
        window: { width_dip: 840, max_visible_rows: 8, preview_width_dip: 310, custom_x: null, custom_y: null },
        apps: { extra_dirs: [], auto_detect_desktop_organizers: true, extra_scan_depth: 4 },
        everything: { max_global_results: 6, max_dedicated_results: 30, extra_filter: '!*.tmp' },
        clipboard: { persist_sqlite: true, max_persisted_items: 500, hotkey: 'Alt+V', capture_enabled: true, capture_images: true, excluded_apps: [] },
        translate: { hotkey: 'Alt+T', target_lang: 'auto', engines: ['google'], openai_base_url: '', openai_model: '', ollama_url: '', ollama_model: '' },
        capture: {
          hotkey: 'Alt+S', pin_hotkey: 'F3', ocr_hotkey: '', save_dir: '', pin_opacity: 100, copy_hex_lowercase: false,
          tool_hotkeys: { rect: 'R', ellipse: 'E', arrow: 'A', pen: 'B', highlighter: 'H', mosaic: 'M', step: 'N', text: 'X', scroll: 'L', pin: 'P', ocr: 'O', ocr_copy: 'Shift+C', translate: 'T', record: 'V' },
        },
        plugin_hotkeys: { 'dev.tomoyo.capture:region': 'F1' },
        update: { auto_check: true, check_interval_hours: 24, repo: 'q871958549/Tomoyo', last_checked_unix: 0 },
        web_searches: [],
      },
      plugins: [
        {
          id: 'dev.tomoyo.capture', name: '原生截图', version: '3.2.0', runtime: 'STDIO', keywords: ['cap'], max_memory_mb: 48,
          declared_permissions: [], granted_permissions: [],
          declared_hotkeys: [
            { id: 'region', label: '全局区域截图', default_hotkey: 'Alt+S' },
            { id: 'pin_clipboard', label: '全局一键贴图', default_hotkey: 'F3' },
          ],
        },
        {
          id: 'dev.tomoyo.clipboard', name: '剪贴板', version: '3.0.0', runtime: 'STDIO', keywords: ['cb'], max_memory_mb: 64,
          declared_permissions: [], granted_permissions: [],
          declared_hotkeys: [{ id: 'open_cb', label: '剪贴板历史', default_hotkey: 'Alt+C' }],
        },
      ],
      flows: [
        { id: 'f1', name: '纯文本直贴', keyword: 'cleanpaste', hotkey: 'Alt+Shift+V', description: '', enabled: true, steps: [{ kind: 'read_clipboard' }] },
      ],
      flows_path: '/home/user/.config/tomoyo/flows.toml',
      mcp_path: '/home/user/.config/tomoyo/mcp.toml',
      running_apps: ['rustdesk'],
      secrets_status: { deepl: false, openai: false },
      hotkey_health: { main: { spec: 'Alt+Space', active: 'Alt+Space', ok: true, disabled: false, reason: '' } },
      config_path: '/home/user/.config/tomoyo/config.toml',
      plugins_dir: '/home/user/.local/share/tomoyo/plugins',
      logs_dir: '/home/user/.local/share/tomoyo/logs',
    };

    const app = mount(SettingsApp, { target: document.getElementById('app')! });
    flushSync();

    // `/` focuses global search input when not typing in an input
    const searchInp = document.querySelector<HTMLInputElement>('[data-settings-search] input')!;
    expect(searchInp).not.toBeNull();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(searchInp);

    // Search "MCP" + Enter switches activeTab='flows' and subFlows='mcp' and clears search popover
    searchInp.value = 'MCP';
    searchInp.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    expect(document.querySelector('[data-settings-search] .hit-pop')).not.toBeNull();
    searchInp.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
    flushSync();
    expect(document.querySelector('button[data-tab="flows"]')?.classList.contains('is-active')).toBe(true);
    expect(document.body.textContent).toContain('MCP 外部工具服务');
    expect(document.querySelector('[data-settings-search] .hit-pop')).toBeNull();
    expect(document.querySelector<HTMLDetailsElement>('details[data-mcp-dev]')?.open).toBe(false);

    // Ctrl+F focuses search; clicking "过滤" hit switches to search/indexing with folded Everything syntax
    document.body.focus();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', ctrlKey: true, bubbles: true, cancelable: true }));
    expect(document.activeElement).toBe(searchInp);
    searchInp.value = 'Everything';
    searchInp.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    document.querySelector<HTMLButtonElement>('[data-search-hit="ev_filter"]')?.click();
    flushSync();
    expect(document.querySelector('button[data-tab="search"]')?.classList.contains('is-active')).toBe(true);
    expect(document.querySelector<HTMLDetailsElement>('details[data-ev-advanced]')?.open).toBe(false);

    // Jump to HotkeysTab via search and verify Unified Hotkey Hub + Linux copy + folded diagnostics
    searchInp.value = 'RustDesk';
    searchInp.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    document.querySelector<HTMLButtonElement>('[data-settings-search] .hit-item')?.click();
    flushSync();
    expect(document.querySelector('button[data-tab="hotkeys"]')?.classList.contains('is-active')).toBe(true);

    const hkText = document.body.textContent || '';
    expect(hkText).not.toContain('Win32');
    expect(hkText).not.toContain('D3D');
    expect(hkText).not.toContain('.exe');
    expect(hkText).toContain('超级面板全局唤起');
    expect(hkText).toContain('全局区域截图');
    expect(hkText).toContain('F1');
    expect(hkText).toContain('纯文本直贴');

    // Diagnostics matrix is closed by default when conflicts === 0, and opens when conflicts > 0
    const diagDetails = document.querySelector<HTMLDetailsElement>('details[data-hotkey-diagnostics]')!;
    expect(diagDetails.open).toBe(false);

    // Reset overridden Screenshot hotkey F1 -> Alt+S inline
    const resetBtn = document.querySelector<HTMLButtonElement>('button[data-reset-plugin-hk="dev.tomoyo.capture:region"]');
    expect(resetBtn).not.toBeNull();
    resetBtn?.click();
    flushSync();
    const lastPluginSave = [...wv.posted].reverse().find((m) => m.cmd === 'save_settings');
    expect((lastPluginSave?.config as { plugin_hotkeys?: Record<string, string> })?.plugin_hotkeys?.['dev.tomoyo.capture:region']).toBeUndefined();

    // Edit in-capture tool hotkey inline (rect -> Q)
    const capDrawer = document.querySelector<HTMLDetailsElement>('details[data-capture-tools-drawer]')!;
    expect(capDrawer.open).toBe(false);
    const rectInp = document.querySelector<HTMLInputElement>('input[data-cap-tool="rect"]')!;
    rectInp.dispatchEvent(new KeyboardEvent('keydown', { key: 'q', code: 'KeyQ', bubbles: true, cancelable: true }));
    flushSync();
    const lastCapSave = [...wv.posted].reverse().find((m) => m.cmd === 'save_settings');
    expect((lastCapSave?.config as { capture?: { tool_hotkeys?: { rect?: string } } })?.capture?.tool_hotkeys?.rect).toBe('Q');

    // Emit conflict audit -> diagnostics details opens automatically
    wv.emit({
      event: 'hotkey_audit',
      report: { total_probed: 12, external_occupied: 1, conflicts: 1, items: [{ spec: 'Alt+C', status: 'conflict', suspects: [] }], recommended_free: {} },
    });
    flushSync();
    expect(diagDetails.open).toBe(true);

    unmount(app);
  });
});
