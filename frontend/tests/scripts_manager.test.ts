import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it } from 'vitest';
import SettingsApp from '../src/apps/settings/SettingsApp.svelte';
import { dispatchSettingsHostEvent, resolveInitialRoutePlan } from '../src/lib/settingsOps';
import { searchSettingsEntries } from '../src/lib/settings_search';
import { setupMockWebView } from './testHelpers';

describe('Script Commands Visual Manager', () => {
  let app: ReturnType<typeof mount> | null = null;
  afterEach(() => {
    if (app) { unmount(app); app = null; }
    document.body.innerHTML = '';
    delete (window as unknown as Record<string, unknown>).__TOMOYO_SETTINGS_INIT__;
  });

  it('routes flows:scripts and finds scripts in global settings search', () => {
    expect(resolveInitialRoutePlan('flows:scripts', [], 'zh')).toEqual({ tab: 'flows', subFlows: 'scripts' });
    const hits = searchSettingsEntries('脚本');
    expect(hits.some((h) => h.id === 'scripts' && h.sub === 'scripts')).toBe(true);
  });

  it('renders curated presets, local scripts, emits IPC commands, and updates on scripts_updated', () => {
    const { posted, emit } = setupMockWebView();
    (window as unknown as Record<string, unknown>).__TOMOYO_SETTINGS_INIT__ = {
      version: '4.1.1',
      platform: 'linux',
      autostart: false,
      plugins: [],
      running_apps: [],
      secrets_status: { deepl: false, openai: false },
      config_path: '/tmp/config.toml',
      plugins_dir: '/tmp/plugins',
      logs_dir: '/tmp/logs',
      initial_route: 'flows:scripts',
      scripts_dir: '/home/u/.local/share/tomoyo/scripts',
      script_presets: [
        {
          id: 'docker-ps', file_name: 'docker-containers.sh', keyword: 'dkps', badge: 'SH', mode: 'inline',
          zh_title: 'Docker / Podman 容器', en_title: 'Docker Containers',
          zh_desc: '列出运行中容器', en_desc: 'List containers', installed: false,
        },
      ],
      scripts: [
        {
          file_name: 'demo.py', path: '/tmp/demo.py', title: 'Demo Tool', keyword: 'demo',
          description: 'Quick helper', mode: 'inline', badge: 'PY', enabled: true, valid: true, super_panel: false, error: '',
        },
      ],
      config: { language: 'zh', theme: 'light', hotkey: 'Alt+Space', window: {}, apps: { extra_dirs: [] }, everything: {}, clipboard: {}, translate: {}, capture: { tool_hotkeys: {} }, update: {}, web_searches: [] },
    };
    const host = document.createElement('div');
    document.body.appendChild(host);
    app = mount(SettingsApp, { target: host });
    flushSync();

    // No forbidden raw form elements in Settings UI
    expect(document.querySelectorAll('textarea, select, input[type="number"]').length).toBe(0);
    expect(document.querySelector('[data-script-preset="docker-ps"]')).not.toBeNull();
    expect(document.querySelector('[data-script-row="demo.py"]')).not.toBeNull();

    // Click One-Click Enable preset
    document.querySelector<HTMLButtonElement>('[data-install-preset="docker-ps"]')?.click();
    flushSync();
    expect(posted.some((m) => m.cmd === 'install_script_preset' && m.preset_id === 'docker-ps')).toBe(true);

    // Pin to Super Panel
    document.querySelector<HTMLButtonElement>('[data-pin-script-sp="demo.py"]')?.click();
    flushSync();
    expect(posted.some((m) => m.cmd === 'toggle_script_super_panel' && m.file_name === 'demo.py' && m.pin === true)).toBe(true);

    // Toggle switch off
    document.querySelector<HTMLButtonElement>('[data-script-row="demo.py"] button[role="switch"]')?.click();
    flushSync();
    expect(posted.some((m) => m.cmd === 'toggle_script_command' && m.file_name === 'demo.py' && m.enabled === false)).toBe(true);

    // Create new script
    const nameInp = document.querySelector<HTMLInputElement>('[data-new-script-name]')!;
    nameInp.value = 'check-vpn';
    nameInp.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    document.querySelector<HTMLButtonElement>('[data-create-script]')?.click();
    flushSync();
    expect(posted.some((m) => m.cmd === 'create_script_command' && m.name === 'check-vpn' && m.lang === 'sh')).toBe(true);

    // Emit scripts_updated event
    emit({
      event: 'scripts_updated',
      ok: true,
      message: '已启用',
      scripts_dir: '/home/u/.local/share/tomoyo/scripts',
      presets: [],
      scripts: [
        {
          file_name: 'docker-containers.sh', path: '/tmp/docker-containers.sh', title: 'Docker Containers',
          keyword: 'dkps', description: 'List containers', mode: 'inline', badge: 'SH', enabled: true, valid: true, error: '',
        },
      ],
    });
    flushSync();
    expect(document.querySelector('[data-script-row="docker-containers.sh"]')).not.toBeNull();

    const st = { scripts: [], scriptPresets: [], scriptsDir: '', cfg: { language: 'zh' } } as unknown as Parameters<typeof dispatchSettingsHostEvent>[1];
    dispatchSettingsHostEvent({ event: 'scripts_updated', ok: true, message: 'ok', scripts: [], presets: [], scripts_dir: '/x' }, st, {
      init: { version: '4.1.1' }, setToast: () => {}, scheduleSave: () => {}, fetchStore: () => {}, handleUpdateStatus: () => {},
    });
    expect(st.scriptsDir).toBe('/x');
  });
});
