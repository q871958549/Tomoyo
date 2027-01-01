import { OFFICIAL_REPO } from './i18n';
import type { CaptureToolHotkeys, SettingsInitPayload, TomoyoConfig } from './types';

export const PLUGIN_CLIPBOARD = 'dev.tomoyo.clipboard';
export const PLUGIN_TRANSLATE = 'dev.tomoyo.translate';
export const PLUGIN_CAPTURE = 'dev.tomoyo.capture';
export const PLUGIN_OCR = 'dev.tomoyo.ocr';
export const PLUGIN_NOTES = 'dev.tomoyo.notes';
export const PLUGIN_MD_EDITOR = 'dev.tomoyo.markdown-editor';

export function isPluginEnabled(cfg: Pick<TomoyoConfig, 'disabled_plugins'>, id: string): boolean {
  const low = id.toLowerCase();
  return !(cfg.disabled_plugins || []).some((x) => x.toLowerCase() === low);
}

export function defaultCaptureToolHotkeys(): CaptureToolHotkeys {
  return {
    rect: 'R', ellipse: 'E', arrow: 'A', pen: 'B', highlighter: 'H', mosaic: 'M', step: 'N',
    text: 'X', scroll: 'L', pin: 'P', ocr: 'O', ocr_copy: 'Shift+C', translate: 'T', record: 'V',
  };
}

export function makeDefaultConfig(): TomoyoConfig {
  return {
    language: 'zh', hotkey: 'Alt+Space', override_conflict_hotkeys: true, suspend_hotkeys_in_fullscreen: true,
    hotkey_excluded_apps: 'rustdesk,raylink,mstsc,parsec,moonlight,todesk,sunloginclient,anydesk'.split(',').map((s) => `${s}.exe`),
    hotkey_local_toggle: 'Ctrl+Alt+Space', hotkey_yield_taskbar_restore: true, theme: 'light',
    hibernate_delay_secs: 15, auto_preview: true, show_filter_bar: true, filter_bar_layout: 'wrap',
    hidden_builtin_filters: [], custom_filters: [],
    typography: { font_family: '', title_weight: 500, subtitle_weight: 400, title_size: 16 },
    disabled_plugins: [],
    window: { width_dip: 840, max_visible_rows: 8, preview_width_dip: 310, custom_height_dip: null, custom_x: null, custom_y: null },
    apps: { extra_dirs: [], auto_detect_desktop_organizers: true, extra_scan_depth: 4 },
    everything: { max_global_results: 6, max_dedicated_results: 30, extra_filter: '' },
    clipboard: { persist_sqlite: true, max_persisted_items: 500, hotkey: 'Alt+V', capture_enabled: true, capture_images: true, excluded_apps: [] },
    translate: { hotkey: 'Alt+T', target_lang: 'auto', engines: ['google', 'mymemory'], openai_base_url: 'https://api.openai.com/v1', openai_model: 'gpt-4o-mini', ollama_url: 'http://127.0.0.1:11434', ollama_model: 'qwen2.5:7b' },
    capture: { hotkey: 'Alt+S', pin_hotkey: 'F3', ocr_hotkey: '', record_hotkey: '', save_dir: '', pin_opacity: 100, copy_hex_lowercase: false, record_format: 'mp4', record_fps: 30, record_audio: 'none', record_cursor: true, tool_hotkeys: defaultCaptureToolHotkeys() },
    super_panel: { enabled: true, hotkey: 'Alt+Q', trigger_mode: 'right_hold', hold_ms: 320, auto_translate_selection: true, excluded_apps: [] },
    input_assist: { snippet_auto_expand: false, trigger_prefix: ';', linux_mouse_super_panel: false },
    update: { auto_check: true, auto_install: false, check_interval_hours: 24, repo: OFFICIAL_REPO, last_checked_unix: 0 },
    plugin_hotkeys: {}, plugin_settings: {}, plugin_display_modes: {}, web_searches: [],
  };
}

const arr = <T>(v: unknown, fb: T[] = []): T[] => (Array.isArray(v) ? (v as T[]) : fb);
const obj = <T extends object>(v: unknown): Partial<T> => (v && typeof v === 'object' ? (v as Partial<T>) : {});

export function hydrateSettingsInit(): SettingsInitPayload {
  const raw = obj<SettingsInitPayload>(window.__TOMOYO_SETTINGS_INIT__);
  const def = makeDefaultConfig(), rc = obj<TomoyoConfig>(raw.config);
  return {
    version: raw.version || '4.0.0', platform: raw.platform || 'linux', autostart: !!raw.autostart,
    plugins: arr(raw.plugins), flows: arr(raw.flows), flows_path: raw.flows_path || '',
    snippets: arr(raw.snippets), snippets_path: raw.snippets_path || '',
    mcp_servers: arr(raw.mcp_servers), mcp_path: raw.mcp_path || '',
    scripts: arr(raw.scripts), script_presets: arr(raw.script_presets), scripts_dir: raw.scripts_dir || '',
    config_path: raw.config_path || '', sync_dir: raw.sync_dir || '',
    plugins_dir: raw.plugins_dir || '', logs_dir: raw.logs_dir || '',
    running_apps: arr(raw.running_apps),
    secrets_status: { deepl: !!raw.secrets_status?.deepl, openai: !!raw.secrets_status?.openai, plugins: obj(raw.secrets_status?.plugins) as Record<string, boolean> },
    hotkey_health: raw.hotkey_health || {}, cached_update: raw.cached_update ?? null,
    official_icons: obj(raw.official_icons) as Record<string, string>,
    system_fonts: arr(raw.system_fonts), initial_route: typeof raw.initial_route === 'string' ? raw.initial_route : '',
    frameless: raw.frameless,
    config: {
      ...def, ...rc,
      filter_bar_layout: rc.filter_bar_layout === 'single' ? 'single' : 'wrap',
      typography: { ...def.typography!, ...obj(rc.typography) },
      window: { ...def.window, ...obj(rc.window) },
      apps: { ...def.apps, ...obj(rc.apps) },
      everything: { ...def.everything, ...obj(rc.everything) },
      clipboard: { ...def.clipboard, ...obj(rc.clipboard) },
      translate: { ...def.translate, ...obj(rc.translate) },
      capture: { ...def.capture, ...obj(rc.capture), tool_hotkeys: { ...def.capture.tool_hotkeys, ...obj(rc.capture?.tool_hotkeys) } },
      super_panel: { ...def.super_panel!, ...obj(rc.super_panel), excluded_apps: arr(rc.super_panel?.excluded_apps) },
      input_assist: { ...def.input_assist!, ...obj(rc.input_assist) },
      update: { ...def.update, ...obj(rc.update) },
      hidden_builtin_filters: arr(rc.hidden_builtin_filters),
      custom_filters: arr(rc.custom_filters),
      disabled_plugins: arr(rc.disabled_plugins),
      suspend_hotkeys_in_fullscreen: rc.suspend_hotkeys_in_fullscreen ?? true,
      hotkey_excluded_apps: arr(rc.hotkey_excluded_apps, def.hotkey_excluded_apps),
      hotkey_local_toggle: typeof rc.hotkey_local_toggle === 'string' ? rc.hotkey_local_toggle : def.hotkey_local_toggle,
      hotkey_yield_taskbar_restore: rc.hotkey_yield_taskbar_restore ?? true,
      plugin_hotkeys: obj(rc.plugin_hotkeys) as Record<string, string>,
      plugin_settings: obj(rc.plugin_settings) as TomoyoConfig['plugin_settings'],
      web_searches: arr(rc.web_searches, def.web_searches),
    },
  };
}

export function normalizeExcludedAppToken(raw: string, isLinux: boolean): string | null {
  let s = raw.trim().toLowerCase();
  if (!s || /[\\/]|\.\./.test(s) || s.length > 64) return null;
  if (!isLinux && !s.endsWith('.exe')) s += '.exe';
  const stem = s.endsWith('.exe') ? s.slice(0, -4) : s;
  return stem && /^[a-z0-9._ -]+$/.test(stem) ? s : null;
}

export function localizeRuntime(kind: string, isEn: boolean): string {
  const k = (kind || '').toLowerCase();
  if (k === 'stdio_jsonrpc' || k === 'stdio') return isEn ? 'Native STDIO' : '原生进程';
  if (k === 'wasm') return 'WASM 沙箱';
  if (k === 'webview') return isEn ? 'On-Demand WebView' : '按需界面';
  return kind;
}

const PERM_ZH: Record<string, string> = {
  clipboard: '剪贴板访问', network: '网络请求', fs: '文件读写', filesystem: '文件读写',
  filesystem_read: '读取本地文件', filesystem_write: '写入本地文件', shell: '执行系统命令',
  shell_exec: '执行系统命令', system_info: '系统基础信息', selection_read: '无痕划词读取',
  process: '进程管理', notification: '系统通知',
};

export const localizePermission = (perm: string, isEn: boolean) => (isEn ? perm : (PERM_ZH[perm.toLowerCase()] ?? perm));

export function resetPluginConfigFields(cfg: TomoyoConfig, pluginId: string) {
  const pidLow = pluginId.toLowerCase(), prefix = `${pidLow}:`;
  const settings = { ...(cfg.plugin_settings || {}) }, displayModes = { ...(cfg.plugin_display_modes || {}) };
  delete settings[pidLow]; delete settings[pluginId]; delete displayModes[pidLow]; delete displayModes[pluginId];
  const hotkeys = Object.fromEntries(Object.entries(cfg.plugin_hotkeys || {}).filter(([k]) => !k.toLowerCase().startsWith(prefix)));
  return { hotkeys, settings, displayModes };
}
