import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import SettingsApp from '../src/apps/settings/SettingsApp.svelte';
import { hydrateSettingsInit } from '../src/lib/defaults';
import { createSettingsState } from '../src/lib/settingsOps';
import { searchSettingsEntries } from '../src/lib/settings_search';

const region = 'dev.tomoyo.capture:region';

function fixture() {
  const payload = hydrateSettingsInit();
  payload.platform = 'linux';
  payload.config.hotkey_local_toggle = 'Ctrl+Alt+Space';
  payload.config.plugin_hotkeys = { [region]: 'F1' };
  payload.plugins = [{
    id: 'dev.tomoyo.capture', name: '原生截图、贴图与录屏 (官方插件)', runtime: 'STDIO', keywords: [], max_memory_mb: 48,
    declared_permissions: [], granted_permissions: [],
    settings_schema: [
      { key: 'save_dir', type: 'dir', label: '截图与录屏默认保存目录' },
      { key: 'pin_opacity', type: 'number', label: '贴图默认不透明度' },
      { key: 'audio', type: 'bool', label: '录屏音频', default: false },
      { key: 'mic', type: 'text', label: '麦克风来源', visible_if: { key: 'audio', equals: true } },
    ],
    declared_hotkeys: [
      { id: 'region', label: '全局区域截图', default_hotkey: 'Alt+S' },
      { id: 'pin_clipboard', label: '一键贴图', default_hotkey: 'F3' },
      { id: 'scroll', label: '全局滚动长截图', default_hotkey: '' },
      { id: 'record', label: '全局区域录屏 (MP4/GIF)', default_hotkey: '' },
    ],
  }];
  payload.flows = [{
    id: 'my-flow', name: '合并段落', keyword: 'mergepara', hotkey: 'Ctrl+Shift+F6', enabled: true,
    description: '', steps: [{ kind: 'trim' }],
  }];
  return payload;
}

const queries = [
  ['快捷键', 'hk_hub'], ['录屏快捷键', 'dev.tomoyo.capture:record'], ['ctrl alt space', 'hk_host_toggle'],
  ['截图快捷键', region], ['怎么改截图键', region], ['截图 快捷键', region], ['修改截屏热键', region],
  ['截图 F1', region], ['Ｆ１', region], ['Screenshot shortcut', region], ['F3', 'dev.tomoyo.capture:pin_clipboard'],
  ['改贴图键', 'dev.tomoyo.capture:pin_clipboard'], ['长截图快捷键', 'dev.tomoyo.capture:scroll'],
  ['远控截图', 'hk_host_toggle'], ['远程截图', 'hk_host_toggle'], ['本机截图', 'hk_host_toggle'],
  ['Ctrl + Alt + 空格', 'hk_host_toggle'], ['remote screenshot', 'hk_host_toggle'],
  ['恢复本机快捷键', 'hk_restore'], ['快捷键冲突', 'hk_diag'], ['快捷键没反应', 'hk_diag'],
  ['快捷键占用', 'hk_diag'], ['hotkey conflict', 'hk_diag'], ['全屏避让', 'hk_fullscreen'],
  ['超级面板快捷键', 'hk_super'], ['Alt+空格', 'main_hk'], ['开机自启', 'autostart'],
  ['深色主题', 'theme'], ['改字体大小', 'font_size'], ['同步回退', 'sync_dir'],
  ['工作流模板', 'flows'], ['合并段落', 'flow:my-flow'], ['ctrl+shift+f6', 'flow:my-flow'],
  ['截图保存路径', 'param:dev.tomoyo.capture:save_dir'], ['贴图透明度', 'param:dev.tomoyo.capture:pin_opacity'],
  ['change screenshot hotkey', region], ['RustDesk', 'hk_remote'], ['任务栏恢复', 'hk_restore'], ['Ctrl+P', 'autopreview'],
  ['截图内马赛克', 'canvas:mosaic'], ['Shift+C', 'canvas:ocr_copy'],
];

describe('Settings jump search', () => {
  const data = createSettingsState(fixture());
  it.each(queries)('ranks “%s” first at %s', (query, id) => {
    expect(searchSettingsEntries(query, 8, data)[0]?.id).toBe(id);
  });

  it('shows only exact live bindings, including overrides and explicit unbinds', () => {
    const st = createSettingsState(fixture());
    const forKey = (q: string) => searchSettingsEntries(q, 8, st);
    expect(forKey('Alt+S')).toHaveLength(0);
    st.cfg.plugin_hotkeys = { [region]: 'F10' };
    expect(forKey('F1')).toHaveLength(0);
    expect(forKey('f10')[0]).toMatchObject({ id: region, spec: 'F10' });
    st.cfg.plugin_hotkeys[region] = '';
    expect(forKey('F10')).toHaveLength(0);
    expect(forKey('截图快捷键')[0]).toMatchObject({ id: region, spec: '' });
    st.cfg.hotkey_local_toggle = 'Pause';
    expect(forKey('Ctrl+Alt+Space')).toHaveLength(0);
    expect(forKey('Pause')[0]).toMatchObject({ id: 'hk_host_toggle', spec: 'Pause' });
  });

  it('indexes only visible plugin field labels without exposing any current values', () => {
    const st = createSettingsState(fixture());
    expect(searchSettingsEntries('麦克风', 8, st)).toEqual([]);
    st.cfg.plugin_settings = { 'dev.tomoyo.capture': { audio: true, mic: 'private-material' } };
    expect(searchSettingsEntries('麦克风', 8, st)[0]?.id).toBe('param:dev.tomoyo.capture:mic');
    expect(searchSettingsEntries('private-material', 8, st)).toEqual([]);
  });

  let app: ReturnType<typeof mount> | undefined;
  afterEach(() => {
    if (app) { unmount(app); app = undefined; }
    delete window.__TOMOYO_SETTINGS_INIT__;
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });

  function setup() {
    window.__TOMOYO_SETTINGS_INIT__ = fixture();
    window.chrome = { webview: { postMessage: vi.fn(), addEventListener: vi.fn(), removeEventListener: vi.fn() } };
    app = mount(SettingsApp, { target: document.body });
    flushSync();
    const input = document.querySelector<HTMLInputElement>('[data-settings-search] input')!;
    const enter = (key: string, isComposing = false) => {
      const event = new KeyboardEvent('keydown', { key, bubbles: true, isComposing, cancelable: true });
      input.dispatchEvent(event);
      flushSync();
    };
    const type = (q: string) => {
      input.focus();
      input.value = q;
      input.dispatchEvent(new Event('input', { bubbles: true }));
      flushSync();
    };
    return { input, enter, type };
  }

  it('handles IME Enter and arrow navigation, focuses the exact recorder, and follows reset', async () => {
    const { input, enter, type } = setup();
    type('截图快捷键');
    expect(document.querySelector('[data-search-hit] kbd')?.textContent).toBe('F1');
    enter('Enter', true);
    expect(document.activeElement).toBe(input);
    expect(input.getAttribute('aria-expanded')).toBe('true');
    enter('ArrowDown');
    expect(input.getAttribute('aria-activedescendant')).toBe('hit-1');
    enter('ArrowUp');
    enter('Enter');
    await tick();
    expect(document.activeElement).toBe(document.querySelector(`[data-plugin-hk="${region}"] .t-hk-box`));
    expect(document.querySelector('.t-hk-box.is-rec')).toBeNull();
    enter('Escape');
    expect(input.getAttribute('aria-expanded')).toBe('false');
    document.querySelector<HTMLButtonElement>(`[data-reset-plugin-hk="${region}"]`)!.click();
    type('截图快捷键');
    expect(document.querySelector('[data-search-hit] kbd')?.textContent).toBe('Alt+S');
  });

  it('opens folded tools and diagnostics and places focus within each result', async () => {
    const { enter, type } = setup();
    for (const [q, target] of [['马赛克', '[data-cap-tool="mosaic"]'], ['快捷键冲突', '[data-hotkey-diagnostics] summary'],
      ['远控截图', '[data-setting="hk_host_toggle"] .t-hk-box'], ['合并段落', '[data-setting="flow:my-flow"] .t-hk-box'],
      ['截图保存路径', '[data-setting="param:dev.tomoyo.capture:save_dir"] input'],
      ['开机自启', '[data-setting="autostart"] [role="switch"]'], ['过滤语法', '[data-ev-advanced] input']]) {
      type(q);
      enter('Enter');
      await tick();
      flushSync();
      expect(document.querySelector(target), q).not.toBeNull();
      expect(document.activeElement, q).toBe(document.querySelector(target));
      expect(document.activeElement?.closest('details:not([open])'), q).toBeNull();
    }
  });
});
