import { applyThemeClass, postHost } from './ipc';
import type { Lang } from './i18n';
import type { StoreItem, StorePageMeta, StoreQueryParams } from '../apps/settings/StoreTab.svelte';
import type {
  CaptureToolHotkeys, HotkeyAuditReport, HotkeyHealthReport, LiveProbeResult, McpProbeResult,
  McpServerEntry, PluginEntry, SecretsStatus, SnippetEntry, TomoyoConfig, UpdateStatus, WorkflowDef,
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
  return [h.main, h.clipboard, h.translate, h.capture, h.pin, h.ocr, h.record]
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
        tab: 'plugins',
        subPlugins: 'store',
        expandedPlugin: null,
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
      subFlows: tab === 'flows' ? (target === 'snippets' ? 'snippets' : target === 'mcp' ? 'mcp' : 'flows') : undefined,
    };
  }
  return null;
}

export interface SettingsEventCtx {
  getCfg: () => TomoyoConfig;
  setCfg: (c: TomoyoConfig) => void;
  getLang: () => Lang;
  getInit: () => { version: string; logs_dir?: string };
  getLogSource: () => string;
  getPlugins: () => PluginEntry[];
  setPlugins: (p: PluginEntry[]) => void;
  getSecretsStatus: () => SecretsStatus;
  setSecretsStatus: (s: SecretsStatus) => void;
  getToastWarn: () => boolean;
  setToast: (msg: string, warn?: boolean) => void;
  scheduleSave: (ms?: number) => void;
  fetchStore: (p?: StoreQueryParams) => void;
  setHotkeyHealth: (h: HotkeyHealthReport) => void;
  setAuditingHotkeys: (v: boolean) => void;
  setHotkeyAudit: (r: HotkeyAuditReport) => void;
  setProbingSpec: (v: string) => void;
  setProbeResult: (r: LiveProbeResult) => void;
  setFolderErr: (e: string) => void;
  setStoreLoading: (v: boolean) => void;
  setStoreItems: (items: StoreItem[]) => void;
  setStoreMeta: (m: StorePageMeta) => void;
  setStoreStatus: (s: string) => void;
  setStoreDetailLoading: (v: boolean) => void;
  setStoreDetail: (d: StoreItem | null) => void;
  setCheckingPluginHealth: (v: boolean) => void;
  setPluginHealth: (h: Record<string, unknown>) => void;
  updateInstalling: (fn: (ids: string[]) => string[]) => void;
  updateInstallErrors: (patch: Record<string, string>) => void;
  setLogMeta: (m: string) => void;
  setLogContent: (c: string) => void;
  setFlows: (f: WorkflowDef[]) => void;
  setSnippets: (s: SnippetEntry[]) => void;
  setMcpServers: (m: McpServerEntry[]) => void;
  setProbingMcp: (s: string) => void;
  setMcpProbe: (r: McpProbeResult) => void;
  setDryRes: (d: Record<string, unknown>) => void;
  setSyncDir: (d: string) => void;
  setConfigPath: (p: string) => void;
  handleUpdateStatus: (st: UpdateStatus | null) => void;
  getInstallProgress: () => { percent: number; message: string; done?: boolean; ok?: boolean } | null;
  setInstallProgress: (p: { percent: number; message: string; done?: boolean; ok?: boolean } | null) => void;
}

export function dispatchSettingsHostEvent(data: Record<string, unknown>, ctx: SettingsEventCtx) {
  const ev = String(data.event || '');
  const lang = ctx.getLang();
  const cfg = ctx.getCfg();
  if (ev === 'settings_saved') {
    if (data.config) ctx.setCfg(data.config as TomoyoConfig);
    const notes = Array.isArray(data.notes) ? (data.notes as string[]) : [];
    if (notes.length > 0) ctx.setToast(`⚠ ${notes[0]}`, true);
  } else if (ev === 'hotkey_health' && data.health) {
    const hh = data.health as HotkeyHealthReport;
    ctx.setHotkeyHealth(hh);
    if (!hasActiveHotkeyConflicts(hh) && ctx.getToastWarn()) {
      ctx.setToast(lang === 'en' ? '✓ All global hotkeys active' : '✓ 所有快捷键已实时生效', false);
    }
  } else if (ev === 'hotkey_audit' && data.report) {
    ctx.setAuditingHotkeys(false);
    ctx.setHotkeyAudit(data.report as HotkeyAuditReport);
  } else if (ev === 'hotkey_probe_result' && data.result) {
    ctx.setProbingSpec('');
    ctx.setProbeResult(data.result as LiveProbeResult);
  } else if (ev === 'conflict_process_terminated') {
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);
    if (data.ok) ctx.setAuditingHotkeys(true);
  } else if (ev === 'folder_picked') {
    if (data.cancelled) return;
    if (data.ok && typeof data.path === 'string') {
      ctx.setFolderErr('');
      if (!cfg.apps.extra_dirs.some((d) => d.toLowerCase() === String(data.path).toLowerCase())) {
        cfg.apps.extra_dirs = [...cfg.apps.extra_dirs, data.path];
        ctx.scheduleSave(0);
      }
    } else if (data.error) ctx.setFolderErr(String(data.error));
  } else if (ev === 'plugin_path_picked') {
    if (!data.cancelled && data.ok && typeof data.path === 'string' && typeof data.plugin_id === 'string' && typeof data.key === 'string') {
      const pid = data.plugin_id.toLowerCase();
      const next = { ...(cfg.plugin_settings || {}) };
      next[pid] = { ...(next[pid] || {}), [data.key]: data.path };
      cfg.plugin_settings = next;
      ctx.scheduleSave(0);
    }
  } else if (ev === 'secrets_status') {
    if (data.status) {
      const st = data.status as { deepl?: boolean; openai?: boolean; plugins?: Record<string, boolean> };
      const cur = ctx.getSecretsStatus();
      ctx.setSecretsStatus({
        deepl: st.deepl ?? cur.deepl,
        openai: st.openai ?? cur.openai,
        plugins: { ...(cur.plugins || {}), ...(st.plugins || {}) },
      });
    }
    if (data.message) ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message}`, !data.ok);
  } else if (ev === 'store_loaded') {
    ctx.setStoreLoading(false);
    const items = Array.isArray(data.items) ? (data.items as StoreItem[]) : [];
    ctx.setStoreItems(items);
    ctx.setStoreMeta({
      total: Number(data.total ?? items.length),
      catalogTotal: Number(data.catalog_total ?? items.length),
      page: Number(data.page ?? 1),
      totalPages: Number(data.total_pages ?? 1),
      categoryCounts: (data.category_counts as Record<string, number>) || {},
    });
    const srcs = Array.isArray(data.sources) ? (data.sources as string[]).join(' · ') : 'Registry';
    const errs = Array.isArray(data.errors) && data.errors.length ? ` (${(data.errors as string[]).join('; ')})` : '';
    ctx.setStoreStatus(srcs + errs);
  } else if (ev === 'plugin_detail') {
    ctx.setStoreDetailLoading(false);
    if (data.ok && data.detail) ctx.setStoreDetail(data.detail as StoreItem);
    else if (data.error) ctx.setToast(`✗ ${data.error}`, true);
  } else if (ev === 'plugin_health_report') {
    ctx.setCheckingPluginHealth(false);
    ctx.setPluginHealth(data);
    const sm = (data.summary || {}) as { healthy?: number; total?: number; mirrors_ok?: number; mirrors_total?: number };
    ctx.setToast(lang === 'en' ? `✓ Plugin health: ${sm.healthy ?? 0}/${sm.total ?? 0} healthy` : `✓ 插件体检完成：${sm.healthy ?? 0}/${sm.total ?? 0} 健康 · 镜像 ${sm.mirrors_ok ?? 0}/${sm.mirrors_total ?? 0} 可达`);
  } else if (ev === 'store_action_result' || ev === 'perm_action_result') {
    if (ev === 'store_action_result') {
      const pid = String(data.plugin_id || ''), req = String(data.requested_id || ''), k = req || pid || '__manual__';
      ctx.updateInstalling((ids) => ids.filter((x) => x !== pid && x !== req && x !== '__manual__'));
      if (data.ok) {
        ctx.updateInstallErrors({ [pid]: '', [req]: '', __manual__: '' });
        if (Array.isArray(data.plugins)) ctx.setPlugins(data.plugins as PluginEntry[]);
        ctx.fetchStore();
      } else ctx.updateInstallErrors({ [k]: String(data.message || '') });
    }
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);
  } else if (ev === 'logs_loaded') {
    const iss = (data.issues || {}) as { warnings?: number; errors?: number; has_crash_report?: boolean };
    ctx.setLogMeta(`${data.source || ctx.getLogSource()} · ERROR ${iss.errors || 0} / WARN ${iss.warnings || 0}${iss.has_crash_report ? ' · 存在崩溃快照' : ''} · ${data.logs_dir || ctx.getInit().logs_dir || ''}`);
    ctx.setLogContent(String(data.content || ''));
    if (data.cleared) ctx.setToast(lang === 'en' ? '✓ Archived logs & crash snapshot' : '✓ 已归档旧日志与崩溃快照');
  } else if (ev === 'diag_bundle_copied') {
    ctx.setToast(lang === 'en' ? '✓ Diagnostic bundle copied' : '✓ 已复制脱敏诊断报告到剪贴板');
  } else if (ev === 'config_backup_exported' && typeof data.json === 'string') {
    downloadBackupJsonFile(data.json);
    ctx.setToast(lang === 'en' ? '✓ Desensitized backup exported' : '✓ 已导出脱敏配置备份（不含 DPAPI 密钥）');
  } else if (ev === 'config_backup_imported') {
    if (data.ok && data.config) {
      const next = data.config as TomoyoConfig;
      ctx.setCfg(next);
      applyThemeClass(next.theme);
      document.documentElement.lang = next.language === 'en' ? 'en' : 'zh-CN';
    }
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);
  } else if (ev === 'flows_saved') {
    if (data.ok && Array.isArray(data.flows)) ctx.setFlows(data.flows as WorkflowDef[]);
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);
  } else if (ev === 'snippets_saved') {
    if (data.ok && Array.isArray(data.snippets)) ctx.setSnippets(data.snippets as SnippetEntry[]);
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);
  } else if (ev === 'mcp_servers_saved') {
    if (data.ok && Array.isArray(data.servers)) ctx.setMcpServers(data.servers as McpServerEntry[]);
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);
  } else if (ev === 'mcp_probe_result') {
    ctx.setProbingMcp('');
    ctx.setMcpProbe(data as unknown as McpProbeResult);
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.name || ''}: ${data.message || ''}`, !data.ok);
  } else if (ev === 'flow_dry_run_result' && data.ok) {
    ctx.setDryRes(data);
  } else if (ev === 'plugin_updates_status' && Array.isArray(data.updates)) {
    const upds = new Map((data.updates as Array<{ id: string; latest_version: string; update_source: string; update_sha256: string }>).map((u) => [u.id.toLowerCase(), u]));
    ctx.setPlugins(ctx.getPlugins().map((p) => { const u = upds.get(p.id.toLowerCase()); return u ? { ...p, update_available: true, latest_version: u.latest_version, update_source: u.update_source, update_sha256: u.update_sha256 } : p; }));
  } else if (ev === 'sync_dir_updated') {
    if (data.cancelled) return;
    if (data.ok) {
      ctx.setSyncDir(String(data.sync_dir || ''));
      if (typeof data.config_path === 'string') ctx.setConfigPath(data.config_path);
      if (data.config) {
        const next = data.config as TomoyoConfig;
        ctx.setCfg(next);
        applyThemeClass(next.theme);
        document.documentElement.lang = next.language === 'en' ? 'en' : 'zh-CN';
      }
    }
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);
  } else if (ev === 'update_status') {
    ctx.handleUpdateStatus((data.status as UpdateStatus) || null);
  } else if (ev === 'update_install_progress' && data.progress) {
    const p = data.progress as { percent?: number; message?: string };
    ctx.setInstallProgress({ percent: Number(p.percent || 5), message: String(p.message || '') });
  } else if (ev === 'update_install_result') {
    const cur = ctx.getInstallProgress();
    ctx.setInstallProgress({ percent: data.ok ? 100 : cur?.percent || 0, message: String(data.message || ''), done: true, ok: !!data.ok });
    ctx.setToast(`${data.ok ? '✓ ' : '✗ '}${data.message || ''}`, !data.ok);
    if (data.ok && data.launched_installer) setTimeout(() => postHost({ cmd: 'close' }), 450);
  }
}
