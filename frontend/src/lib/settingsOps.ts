import { applyThemeClass, postHost } from './ipc';
import type { Lang } from './i18n';
import type { StoreItem, StorePageMeta, StoreQueryParams } from '../apps/settings/StoreTab.svelte';
import type {
  CaptureToolHotkeys, ConfigSnapshotInfo, HotkeyAuditReport, HotkeyHealthReport, LiveProbeResult,
  McpProbeResult, McpServerEntry, PluginEntry, ScriptCommandEntry, ScriptPresetEntry, SecretsStatus, SettingsInitPayload, SnippetEntry,
  SyncDiffPreview, TomoyoConfig, UpdateStatus, WorkflowDef,
} from './types';

export function patchSuperPanelConfig(
  cfg: TomoyoConfig,
  patch: Partial<NonNullable<TomoyoConfig['super_panel']>>,
): NonNullable<TomoyoConfig['super_panel']> {
  const cur = cfg.super_panel ?? {
    enabled: true, hotkey: 'Alt+Q', trigger_mode: 'right_hold',
    hold_ms: 320, auto_translate_selection: true, excluded_apps: [],
  };
  return { ...cur, ...patch };
}

export function syncCaptureToolHotkeys(
  cfg: TomoyoConfig,
  nextTools: CaptureToolHotkeys,
  resetPluginBag = false,
): void {
  cfg.capture.tool_hotkeys = { ...nextTools };
  const bag = cfg.plugin_settings?.['dev.tomoyo.capture'];
  if (bag) {
    const nextBag = { ...bag };
    for (const [k, v] of Object.entries(nextTools)) {
      if (resetPluginBag) delete nextBag[`tool_${k}`];
      else if (`tool_${k}` in nextBag) nextBag[`tool_${k}`] = v;
    }
    cfg.plugin_settings = { ...(cfg.plugin_settings || {}), 'dev.tomoyo.capture': nextBag };
  }
}

export function isEditableKeyTarget(t: EventTarget | null): boolean {
  const el = (t as HTMLElement | null) ?? (typeof document !== 'undefined' ? (document.activeElement as HTMLElement | null) : null);
  if (!el) return false;
  const tag = el.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || !!el.isContentEditable || !!el.closest?.('.is-rec');
}

export function computeDisabledPlugins(current: string[] | undefined, id: string, enabled: boolean): string[] {
  const low = id.toLowerCase();
  const next = (current || []).filter((x) => x.toLowerCase() !== low);
  return enabled ? next : [...next, low];
}

export function downloadBackupJsonFile(json: string) {
  const blob = new Blob([json], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `tomoyo-backup-${new Date().toISOString().slice(0, 10)}.json`;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export function hasActiveHotkeyConflicts(h: HotkeyHealthReport): boolean {
  return [h.main, h.clipboard, h.translate, h.capture, h.pin, h.ocr, h.record, h.super_panel, h.local_toggle]
    .some((s) => s && !s.disabled && !s.ok && s.spec);
}

export interface RoutePlan {
  tab: 'core' | 'search' | 'hotkeys' | 'flows' | 'plugins' | 'system';
  subSearch?: string;
  subFlows?: string;
  subPlugins?: string;
  subSystem?: string;
  expandedPlugin?: string | null;
  searchCatalogQuery?: string;
  warnToast?: string;
  scrollTop?: boolean;
}

export function resolveInitialRoutePlan(route: string, plugins: PluginEntry[], lang: Lang): RoutePlan | null {
  const clean = route.trim(), sep = clean.indexOf(':');
  const tab = (sep >= 0 ? clean.slice(0, sep) : clean).trim();
  const target = (sep >= 0 ? clean.slice(sep + 1) : '').trim();
  if (tab === 'plugins') {
    const hit = target && target !== 'store' ? plugins.find((p) => p.id.toLowerCase() === target.toLowerCase()) : null;
    if (target === 'store' || (target && !hit)) {
      return {
        tab: 'plugins', subPlugins: 'store', expandedPlugin: null,
        searchCatalogQuery: target && target !== 'store' ? target : undefined,
        warnToast: target && target !== 'store'
          ? (lang === 'en' ? `Plugin ${target} not installed — searching Catalog` : `插件 ${target} 尚未安装，已跳转插件市场搜索`)
          : undefined,
        scrollTop: true,
      };
    }
    return { tab: 'plugins', subPlugins: 'installed', expandedPlugin: hit ? hit.id : null, scrollTop: true };
  }
  if (tab === 'system') return { tab: 'system', subSystem: target === 'logs' ? 'logs' : 'updates' };
  if (tab === 'hotkeys' || tab === 'flows' || tab === 'search' || tab === 'core') {
    return {
      tab,
      subSearch: tab === 'search' ? (target === 'web' ? 'web' : 'indexing') : undefined,
      subFlows: tab === 'flows' ? (target === 'snippets' ? 'snippets' : target === 'mcp' ? 'mcp' : target === 'scripts' ? 'scripts' : 'flows') : undefined,
    };
  }
  return null;
}

export interface SettingsRuntimeState {
  cfg: TomoyoConfig;
  autostart: boolean;
  syncDir: string;
  syncOpen: boolean;
  syncLoading: boolean;
  syncPreview: SyncDiffPreview | null;
  syncSnapshots: ConfigSnapshotInfo[];
  restoringSnap: string;
  systemFonts: string[];
  configPath: string;
  plugins: PluginEntry[];
  flows: WorkflowDef[];
  snippets: SnippetEntry[];
  mcpServers: McpServerEntry[];
  probingMcp: string;
  mcpProbe: McpProbeResult | null;
  scripts: ScriptCommandEntry[];
  scriptPresets: ScriptPresetEntry[];
  scriptsDir: string;
  dryRes: Record<string, unknown> | null;
  secretsStatus: SecretsStatus;
  hotkeyHealth: HotkeyHealthReport;
  toastMsg: string;
  toastWarn: boolean;
  folderErr: string;
  hotkeyAudit: HotkeyAuditReport | null;
  auditingHotkeys: boolean;
  probingSpec: string;
  probeResult: LiveProbeResult | null;
  storeLoaded: boolean;
  storeLoading: boolean;
  storeItems: StoreItem[];
  storeMeta: StorePageMeta;
  storeStatus: string;
  storeDetail: StoreItem | null;
  storeDetailLoading: boolean;
  pluginHealth: Record<string, unknown> | null;
  checkingPluginHealth: boolean;
  logSource: string;
  logErrorsOnly: boolean;
  logContent: string;
  logMeta: string;
  updateStatus: UpdateStatus | null;
  checkingUpdates: boolean;
  updatePulse: boolean;
  updatesCheckedOnce: boolean;
  installProgress: { percent: number; message: string; done?: boolean; ok?: boolean } | null;
  installingIds: string[];
  installErrors: Record<string, string>;
}

export function createSettingsState(init: SettingsInitPayload): SettingsRuntimeState {
  return {
    cfg: init.config, autostart: init.autostart, syncDir: init.sync_dir || '',
    syncOpen: false, syncLoading: false, syncPreview: null, syncSnapshots: [], restoringSnap: '',
    systemFonts: init.system_fonts || [], configPath: init.config_path || '',
    plugins: init.plugins, flows: init.flows || [], snippets: init.snippets || [],
    mcpServers: init.mcp_servers || [], probingMcp: '', mcpProbe: null,
    scripts: init.scripts || [], scriptPresets: init.script_presets || [], scriptsDir: init.scripts_dir || '', dryRes: null,
    secretsStatus: init.secrets_status, hotkeyHealth: init.hotkey_health || {},
    toastMsg: '', toastWarn: false, folderErr: '',
    hotkeyAudit: null, auditingHotkeys: false, probingSpec: '', probeResult: null,
    storeLoaded: false, storeLoading: false, storeItems: [],
    storeMeta: { total: 0, catalogTotal: 0, page: 1, totalPages: 1, categoryCounts: {} },
    storeStatus: '', storeDetail: null, storeDetailLoading: false,
    pluginHealth: null, checkingPluginHealth: false,
    logSource: 'tomoyo.log', logErrorsOnly: false, logContent: '', logMeta: '',
    updateStatus: init.cached_update ?? null, checkingUpdates: false, updatePulse: false, updatesCheckedOnce: false,
    installProgress: null, installingIds: [], installErrors: {},
  };
}

export interface SettingsEventActions {
  init: { version: string; logs_dir?: string };
  setToast: (msg: string, warn?: boolean) => void;
  scheduleSave: (ms?: number) => void;
  fetchStore: (p?: StoreQueryParams) => void;
  handleUpdateStatus: (st: UpdateStatus | null) => void;
}

function applyIncomingConfig(st: SettingsRuntimeState, next: TomoyoConfig) {
  st.cfg = next;
  applyThemeClass(next.theme);
  document.documentElement.lang = next.language === 'en' ? 'en' : 'zh-CN';
}

export function dispatchSettingsHostEvent(data: Record<string, unknown>, st: SettingsRuntimeState, act: SettingsEventActions) {
  const ev = String(data.event || '');
  const lang: Lang = st.cfg.language === 'en' ? 'en' : 'zh';
  const toastRes = () => act.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);

  if (ev === 'settings_saved') {
    if (data.config) st.cfg = data.config as TomoyoConfig;
    const notes = Array.isArray(data.notes) ? (data.notes as string[]) : [];
    if (notes.length > 0) act.setToast(`⚠ ${notes[0]}`, true);
  } else if (ev === 'hotkey_health' && data.health) {
    const hh = data.health as HotkeyHealthReport;
    st.hotkeyHealth = hh;
    if (!hasActiveHotkeyConflicts(hh) && st.toastWarn) act.setToast(lang === 'en' ? '✓ All global hotkeys active' : '✓ 所有快捷键已实时生效', false);
  } else if (ev === 'hotkey_audit' && data.report) {
    st.auditingHotkeys = false;
    st.hotkeyAudit = data.report as HotkeyAuditReport;
  } else if (ev === 'hotkey_probe_result' && data.result) {
    st.probingSpec = '';
    st.probeResult = data.result as LiveProbeResult;
  } else if (ev === 'conflict_process_terminated') {
    toastRes();
    if (data.ok) st.auditingHotkeys = true;
  } else if (ev === 'folder_picked') {
    if (data.cancelled) return;
    if (data.ok && typeof data.path === 'string') {
      st.folderErr = '';
      if (!st.cfg.apps.extra_dirs.some((d) => d.toLowerCase() === String(data.path).toLowerCase())) {
        st.cfg.apps.extra_dirs = [...st.cfg.apps.extra_dirs, data.path];
        act.scheduleSave(0);
      }
    } else if (data.error) st.folderErr = String(data.error);
  } else if (ev === 'plugin_path_picked') {
    if (!data.cancelled && data.ok && typeof data.path === 'string' && typeof data.plugin_id === 'string' && typeof data.key === 'string') {
      const pid = data.plugin_id.toLowerCase(), next = { ...(st.cfg.plugin_settings || {}) };
      next[pid] = { ...(next[pid] || {}), [data.key]: data.path };
      st.cfg.plugin_settings = next;
      act.scheduleSave(0);
    }
  } else if (ev === 'secrets_status') {
    if (data.status) {
      const s = data.status as { deepl?: boolean; openai?: boolean; plugins?: Record<string, boolean> };
      st.secretsStatus = { deepl: s.deepl ?? st.secretsStatus.deepl, openai: s.openai ?? st.secretsStatus.openai, plugins: { ...(st.secretsStatus.plugins || {}), ...(s.plugins || {}) } };
    }
    if (data.message) toastRes();
  } else if (ev === 'store_loaded') {
    st.storeLoading = false;
    const items = Array.isArray(data.items) ? (data.items as StoreItem[]) : [];
    st.storeItems = items;
    st.storeMeta = {
      total: Number(data.total ?? items.length), catalogTotal: Number(data.catalog_total ?? items.length),
      page: Number(data.page ?? 1), totalPages: Number(data.total_pages ?? 1),
      categoryCounts: (data.category_counts as Record<string, number>) || {},
    };
    const srcs = Array.isArray(data.sources) ? (data.sources as string[]).join(' · ') : 'Registry';
    const errs = Array.isArray(data.errors) && data.errors.length ? ` (${(data.errors as string[]).join('; ')})` : '';
    st.storeStatus = srcs + errs;
  } else if (ev === 'plugin_detail') {
    st.storeDetailLoading = false;
    if (data.ok && data.detail) st.storeDetail = data.detail as StoreItem;
    else if (data.error) act.setToast(`✗ ${data.error}`, true);
  } else if (ev === 'plugin_health_report') {
    st.checkingPluginHealth = false;
    st.pluginHealth = data;
    const sm = (data.summary || {}) as { healthy?: number; total?: number; mirrors_ok?: number; mirrors_total?: number };
    act.setToast(lang === 'en' ? `✓ Plugin health: ${sm.healthy ?? 0}/${sm.total ?? 0} healthy` : `✓ 插件体检完成：${sm.healthy ?? 0}/${sm.total ?? 0} 健康 · 镜像 ${sm.mirrors_ok ?? 0}/${sm.mirrors_total ?? 0} 可达`);
  } else if (ev === 'store_action_result' || ev === 'perm_action_result') {
    if (ev === 'store_action_result') {
      const pid = String(data.plugin_id || ''), req = String(data.requested_id || ''), k = req || pid || '__manual__';
      st.installingIds = st.installingIds.filter((x) => x !== pid && x !== req && x !== '__manual__');
      if (data.ok) {
        st.installErrors = { ...st.installErrors, [pid]: '', [req]: '', __manual__: '' };
        if (Array.isArray(data.plugins)) st.plugins = data.plugins as PluginEntry[];
        act.fetchStore();
      } else st.installErrors = { ...st.installErrors, [k]: String(data.message || '') };
    }
    toastRes();
  } else if (ev === 'logs_loaded') {
    const iss = (data.issues || {}) as { warnings?: number; errors?: number; has_crash_report?: boolean };
    st.logMeta = `${data.source || st.logSource} · ERROR ${iss.errors || 0} / WARN ${iss.warnings || 0}${iss.has_crash_report ? ' · 存在崩溃快照' : ''} · ${data.logs_dir || act.init.logs_dir || ''}`;
    st.logContent = String(data.content || '');
    if (data.cleared) act.setToast(lang === 'en' ? '✓ Archived logs & crash snapshot' : '✓ 已归档旧日志与崩溃快照');
  } else if (ev === 'diag_bundle_copied') {
    act.setToast(lang === 'en' ? '✓ Diagnostic bundle copied' : '✓ 已复制脱敏诊断报告到剪贴板');
  } else if (ev === 'config_backup_exported' && typeof data.json === 'string') {
    downloadBackupJsonFile(data.json);
    act.setToast(lang === 'en' ? '✓ Desensitized backup exported' : '✓ 已导出脱敏配置备份（不含 DPAPI 密钥）');
  } else if (ev === 'config_backup_imported') {
    if (data.ok && data.config) applyIncomingConfig(st, data.config as TomoyoConfig);
    toastRes();
  } else if (ev === 'flows_saved') {
    if (data.ok && Array.isArray(data.flows)) st.flows = data.flows as WorkflowDef[];
    toastRes();
  } else if (ev === 'snippets_saved') {
    if (data.ok && Array.isArray(data.snippets)) st.snippets = data.snippets as SnippetEntry[];
    toastRes();
  } else if (ev === 'mcp_servers_saved') {
    if (data.ok && Array.isArray(data.servers)) st.mcpServers = data.servers as McpServerEntry[];
    toastRes();
  } else if (ev === 'mcp_discovered') {
    if (Array.isArray(data.servers)) st.mcpServers = data.servers as McpServerEntry[];
    toastRes();
  } else if (ev === 'scripts_updated') {
    if (Array.isArray(data.scripts)) st.scripts = data.scripts as ScriptCommandEntry[];
    if (Array.isArray(data.presets)) st.scriptPresets = data.presets as ScriptPresetEntry[];
    if (typeof data.scripts_dir === 'string') st.scriptsDir = data.scripts_dir;
    if (data.message) toastRes();
  } else if (ev === 'mcp_probe_result') {
    st.probingMcp = '';
    st.mcpProbe = data as unknown as McpProbeResult;
    act.setToast(`${data.ok ? '✓ ' : '✗ '}${data.name || ''}: ${data.message || ''}`, !data.ok);
  } else if (ev === 'wayland_shortcut_config_opened') {
    toastRes();
  } else if (ev === 'flow_dry_run_result' && data.ok) {
    st.dryRes = data;
  } else if (ev === 'plugin_updates_status' && Array.isArray(data.updates)) {
    const upds = new Map((data.updates as Array<{ id: string; latest_version: string; update_source: string; update_sha256: string }>).map((u) => [u.id.toLowerCase(), u]));
    st.plugins = st.plugins.map((p) => { const u = upds.get(p.id.toLowerCase()); return u ? { ...p, update_available: true, latest_version: u.latest_version, update_source: u.update_source, update_sha256: u.update_sha256 } : p; });
  } else if (ev === 'sync_dir_updated') {
    if (data.cancelled) return;
    if (data.ok) {
      st.syncDir = String(data.sync_dir || '');
      if (typeof data.config_path === 'string') st.configPath = data.config_path;
      if (data.config) applyIncomingConfig(st, data.config as TomoyoConfig);
      if (st.syncOpen) postHost({ cmd: 'preview_sync' });
    }
    toastRes();
  } else if (ev === 'sync_preview_ready') {
    st.syncLoading = false;
    if (data.ok && data.preview) {
      const pv = data.preview as SyncDiffPreview;
      st.syncPreview = pv;
      st.syncSnapshots = Array.isArray(pv.snapshots) ? pv.snapshots : [];
    } else {
      if (Array.isArray(data.snapshots)) st.syncSnapshots = data.snapshots as ConfigSnapshotInfo[];
      if (data.message) toastRes();
    }
  } else if (ev === 'sync_snapshot_restored') {
    st.restoringSnap = '';
    if (data.ok && data.config) {
      applyIncomingConfig(st, data.config as TomoyoConfig);
      if (Array.isArray(data.snapshots)) st.syncSnapshots = data.snapshots as ConfigSnapshotInfo[];
      if (st.syncOpen) postHost({ cmd: 'preview_sync' });
    }
    toastRes();
  } else if (ev === 'update_status') {
    act.handleUpdateStatus((data.status as UpdateStatus) || null);
  } else if (ev === 'update_install_progress' && data.progress) {
    const p = data.progress as { percent?: number; message?: string };
    st.installProgress = { percent: Number(p.percent || 5), message: String(p.message || '') };
  } else if (ev === 'update_install_result') {
    st.installProgress = { percent: data.ok ? 100 : st.installProgress?.percent || 0, message: String(data.message || ''), done: true, ok: !!data.ok };
    toastRes();
    if (data.ok && data.launched_installer) setTimeout(() => postHost({ cmd: 'close' }), 450);
  }
}
