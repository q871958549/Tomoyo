<script lang="ts">
  import { onMount } from 'svelte';
  import { hydrateSettingsInit, resetPluginConfigFields } from '../../lib/defaults';
  import { assignCoreHotkeyWithSwap, type CoreHotkeySlot } from '../../lib/hotkeys';
  import { applyThemeClass, applyTypographyFont, installErrorTelemetry, postHost, subscribeHost } from '../../lib/ipc';
  import { OFFICIAL_REPO, tr, type Lang } from '../../lib/i18n';
  import { computeDisabledPlugins, dispatchSettingsHostEvent, resolveInitialRoutePlan } from '../../lib/settingsOps';
  import type { SettingSearchEntry } from '../../lib/settingsSearch';
  import type {
    CustomFilterTab, HotkeyAuditReport, HotkeyHealthReport, LiveProbeResult,
    McpProbeResult, McpServerEntry, ReleaseInfo, SnippetEntry, TomoyoConfig, UpdateStatus, WorkflowDef,
  } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import AppearanceTab from './AppearanceTab.svelte';
  import FlowsTab from './FlowsTab.svelte';
  import GeneralTab from './GeneralTab.svelte';
  import HotkeysTab from './HotkeysTab.svelte';
  import LogsTab from './LogsTab.svelte';
  import PluginsTab from './PluginsTab.svelte';
  import SearchClipTab from './SearchClipTab.svelte';
  import SettingsSidebar, { type SettingsTabId } from './SettingsSidebar.svelte';
  import SettingsTitlebar from './SettingsTitlebar.svelte';
  import StoreTab, { type StoreItem, type StorePageMeta, type StoreQueryParams } from './StoreTab.svelte';
  import UpdatesTab from './UpdatesTab.svelte';
  import WebSearchTab from './WebSearchTab.svelte';

  const init = hydrateSettingsInit();

  let cfg = $state<TomoyoConfig>(init.config);
  let autostart = $state(init.autostart);
  let syncDir = $state(init.sync_dir || ''), systemFonts = $state<string[]>(init.system_fonts || []);
  let configPath = $state(init.config_path || '');
  let plugins = $state(init.plugins);
  let flows = $state<WorkflowDef[]>(init.flows || []);
  let snippets = $state<SnippetEntry[]>(init.snippets || []);
  let mcpServers = $state<McpServerEntry[]>(init.mcp_servers || []), probingMcp = $state(''), mcpProbe = $state<McpProbeResult | null>(null);
  let dryRes = $state<Record<string, unknown> | null>(null);
  let pluginUpdateCount = $derived(plugins.filter((p) => p.update_available).length);
  let secretsStatus = $state(init.secrets_status);
  let hotkeyHealth = $state<HotkeyHealthReport>(init.hotkey_health || {});
  let activeTab = $state<SettingsTabId>('core');
  let subCore = $state('general');
  let subSearch = $state('indexing');
  let subFlows = $state('flows');
  let subPlugins = $state('installed');
  let subSystem = $state('updates');
  let expandedPlugin = $state<string | null>(null);
  let toastMsg = $state('');
  let toastWarn = $state(false);
  let folderErr = $state('');

  let hotkeyAudit = $state<HotkeyAuditReport | null>(null);
  let auditingHotkeys = $state(false);
  let probingSpec = $state('');
  let probeResult = $state<LiveProbeResult | null>(null);

  let storeLoaded = $state(false), storeLoading = $state(false), storeItems = $state<StoreItem[]>([]);
  let storeMeta = $state<StorePageMeta>({ total: 0, catalogTotal: 0, page: 1, totalPages: 1, categoryCounts: {} });
  let storeStatus = $state(''), storeDetail = $state<StoreItem | null>(null), storeDetailLoading = $state(false);
  let pluginHealth = $state<Record<string, unknown> | null>(null), checkingPluginHealth = $state(false);
  let logSource = $state('tomoyo.log'), logErrorsOnly = $state(false), logContent = $state(''), logMeta = $state('');
  let updateStatus = $state<UpdateStatus | null>(init.cached_update ?? null), checkingUpdates = $state(false), updatePulse = $state(false), updatesCheckedOnce = $state(false);
  let checkStartedAt = 0, manualUpdateCheck = false, checkTimer: ReturnType<typeof setTimeout> | null = null;
  let installProgress = $state<{ percent: number; message: string; done?: boolean; ok?: boolean } | null>(null);

  let lang = $derived<Lang>(cfg.language === 'en' ? 'en' : 'zh');
  $effect(() => { applyTypographyFont(cfg.typography?.font_family, systemFonts); });
  let saveTimer: ReturnType<typeof setTimeout> | null = null;

  let conflictSlots = $derived.by(() => {
    const out: Array<{ label: string; st: typeof hotkeyHealth.main; on: boolean }> = [
      { label: lang === 'en' ? 'Launcher' : '主启动器', st: hotkeyHealth.main, on: true },
    ];
    for (const [k, st] of Object.entries(hotkeyHealth.plugins || {})) {
      const [pid, hkId] = k.split(':');
      const pName = plugins.find((p) => p.id.toLowerCase() === pid)?.name || pid;
      out.push({ label: `${pName}${hkId ? ` (${hkId})` : ''}`, st, on: true });
    }
    return out.filter((e) => e.on && e.st && !e.st.disabled && !e.st.ok && e.st.spec);
  });
  function jumpToHotkeyConflict() { switchTab('hotkeys'); }
  function onToggleOverride(v: boolean) { cfg.override_conflict_hotkeys = v; scheduleSave(0); setTimeout(runHotkeyAudit, 260); }
  function onUpdateFilters(hidden: string[], custom: CustomFilterTab[], layout?: string) {
    cfg.hidden_builtin_filters = hidden; cfg.custom_filters = custom;
    if (layout) cfg.filter_bar_layout = layout;
    scheduleSave(0);
  }
  function onUpdateAvoidance(fullscreen: boolean, excluded: string[], localToggle?: string, taskbarRestore?: boolean) {
    cfg.suspend_hotkeys_in_fullscreen = fullscreen;
    cfg.hotkey_excluded_apps = excluded;
    if (localToggle !== undefined) cfg.hotkey_local_toggle = localToggle;
    if (taskbarRestore !== undefined) cfg.hotkey_yield_taskbar_restore = taskbarRestore;
    scheduleSave(0);
  }
  function onUpdatePluginConfig(hotkeys: Record<string, string>, settings: Record<string, Record<string, string | number | boolean>>, displayModes?: Record<string, string>) {
    cfg.plugin_hotkeys = hotkeys; cfg.plugin_settings = settings;
    if (displayModes !== undefined) { cfg.plugin_display_modes = displayModes; scheduleSave(0); }
    else scheduleSave(120);
  }
  function onResetPluginConfig(pluginId: string) {
    const r = resetPluginConfigFields(cfg, pluginId);
    onUpdatePluginConfig(r.hotkeys, r.settings, r.displayModes);
    setToast(lang === 'en' ? '✓ Plugin defaults restored' : '✓ 已恢复该插件默认设置');
  }
  function onSaveFlows(next: WorkflowDef[]) { flows = next; postHost({ cmd: 'save_flows', flows: $state.snapshot(next) }); }
  function onSaveSnippets(next: SnippetEntry[]) { snippets = next; postHost({ cmd: 'save_snippets', snippets: $state.snapshot(next) }); }
  function onSaveMcp(next: McpServerEntry[]) { mcpServers = next; postHost({ cmd: 'save_mcp_servers', servers: $state.snapshot(next) }); }
  function onProbeMcp(srv: McpServerEntry) { probingMcp = srv.name; mcpProbe = null; postHost({ cmd: 'probe_mcp_server', server: $state.snapshot(srv) }); }
  function onTogglePlugin(id: string, enabled: boolean) {
    cfg.disabled_plugins = computeDisabledPlugins(cfg.disabled_plugins, id, enabled);
    scheduleSave(0);
    setTimeout(() => postHost({ cmd: 'check_hotkey_health' }), 260);
  }

  function setToast(msg: string, warn = false) { toastMsg = msg; toastWarn = warn; }
  function saveNow() { postHost({ cmd: 'save_settings', config: $state.snapshot(cfg), autostart }); setToast(`✓ ${tr(lang, 'toast_saved')} · ${new Date().toLocaleTimeString()}`); }
  function scheduleSave(delayMs = 0) { if (saveTimer) clearTimeout(saveTimer); if (delayMs <= 0) saveNow(); else saveTimer = setTimeout(saveNow, delayMs); }
  function runHotkeyAudit() { auditingHotkeys = true; postHost({ cmd: 'audit_hotkeys' }); }
  function probeHotkeyOwner(spec: string) { probingSpec = spec; probeResult = null; postHost({ cmd: 'probe_hotkey_owner', spec }); }
  function applyFreeKey(slot: CoreHotkeySlot, key: string) {
    const swapped = assignCoreHotkeyWithSwap(cfg, slot, key, { main: true, clipboard: false, translate: false, capture: false, pin: false, ocr: false, record: false });
    scheduleSave(0);
    if (swapped) setToast(lang === 'en' ? '✓ Updated & swapped duplicate key cleanly' : '✓ 已生效（检测到重复绑定，已自动与原槽位互换）');
    setTimeout(runHotkeyAudit, 260);
  }

  function switchTab(id: typeof activeTab) {
    activeTab = id;
    if (id === 'hotkeys' && !hotkeyAudit && !auditingHotkeys) runHotkeyAudit();
    else if (id === 'plugins' && subPlugins === 'store' && !storeLoaded) { storeLoaded = true; fetchStore(); }
    else if (id === 'system' && subSystem === 'logs') refreshLogs();
    else if (id === 'system' && subSystem === 'updates' && !updatesCheckedOnce) {
      updatesCheckedOnce = true;
      if (!updateStatus || Math.floor(Date.now() / 1000) - (updateStatus.checked_at_unix || 0) > 300) checkUpdatesNow(false);
    }
  }

  function applySearchHit(hit: SettingSearchEntry) {
    if (hit.sub) {
      if (hit.tab === 'core') subCore = hit.sub;
      else if (hit.tab === 'search') subSearch = hit.sub;
      else if (hit.tab === 'flows') subFlows = hit.sub;
      else if (hit.tab === 'plugins') subPlugins = hit.sub;
      else if (hit.tab === 'system') subSystem = hit.sub;
    }
    if (hit.pluginId) expandedPlugin = hit.pluginId;
    switchTab(hit.tab);
  }

  function applyInitialRoute(route: string) {
    const plan = resolveInitialRoutePlan(route, plugins, lang);
    if (!plan) return;
    if (plan.subSearch) subSearch = plan.subSearch;
    if (plan.subFlows) subFlows = plan.subFlows;
    if (plan.subPlugins) subPlugins = plan.subPlugins;
    if (plan.subSystem) subSystem = plan.subSystem;
    if (plan.expandedPlugin !== undefined) expandedPlugin = plan.expandedPlugin;
    if (plan.searchCatalogQuery) {
      storeLoaded = true;
      fetchStore({ query: plan.searchCatalogQuery, category: 'all', runtime: 'all', sort: 'default', page: 1 });
    }
    if (plan.warnToast) setToast(plan.warnToast, true);
    switchTab(plan.tab);
    if (plan.scrollTop) document.querySelector('.scroll')?.scrollTo?.(0, 0);
  }

  function fetchStore(p?: StoreQueryParams) {
    storeLoading = true;
    postHost({
      cmd: 'fetch_store',
      sources: cfg.plugin_registries?.length ? cfg.plugin_registries : ['registry/index.json'],
      query: p?.query || '', category: p?.category || 'all', runtime: p?.runtime || 'all',
      sort: p?.sort || 'default', page: p?.page || 1, page_size: 24, force_refresh: !!p?.force_refresh,
    });
  }
  function inspectStoreDetail(pluginId: string) {
    storeDetailLoading = true; storeDetail = null;
    postHost({ cmd: 'fetch_plugin_detail', plugin_id: pluginId, sources: cfg.plugin_registries?.length ? cfg.plugin_registries : ['registry/index.json'] });
  }
  let installingIds = $state<string[]>([]), installErrors = $state<Record<string, string>>({});
  function runStoreInstall(id: string, source: string, sha256: string) {
    const k = id || '__manual__'; installErrors = { ...installErrors, [k]: '' };
    if (!installingIds.includes(k)) installingIds = [...installingIds, k];
    postHost({ cmd: 'install_plugin', plugin_id: id, source, sha256 });
  }
  function checkPluginHealth() {
    checkingPluginHealth = true;
    postHost({ cmd: 'check_plugin_health', sources: cfg.plugin_registries?.length ? cfg.plugin_registries : ['registry/index.json'] });
  }
  function refreshLogs() { postHost({ cmd: 'read_logs', source: logSource, errors_only: logErrorsOnly }); }
  function checkUpdatesNow(manual = true) {
    if (checkTimer) { clearTimeout(checkTimer); checkTimer = null; }
    checkingUpdates = true; checkStartedAt = Date.now(); manualUpdateCheck = manual;
    postHost({ cmd: 'check_updates', repo: cfg.update.repo || OFFICIAL_REPO });
  }
  function installRelease(rel: ReleaseInfo) {
    installProgress = { percent: 4, message: lang === 'en' ? 'Downloading & verifying SHA-256…' : '正在下载安装包并校验 SHA-256…' };
    postHost({ cmd: 'install_update', release: rel });
  }
  function onThemePick(name: string) { cfg.theme = name; applyThemeClass(name); postHost({ cmd: 'sync_theme', theme: name }); scheduleSave(0); }
  function onLanguageChange(code: Lang) { cfg.language = code; document.documentElement.lang = code === 'en' ? 'en' : 'zh-CN'; scheduleSave(0); }
  function onAutostartChange(v: boolean) { autostart = v; scheduleSave(0); }

  onMount(() => {
    installErrorTelemetry('settings_ui');
    applyThemeClass(cfg.theme);
    document.documentElement.lang = lang === 'en' ? 'en' : 'zh-CN';
    setToast(tr(lang, 'toast_ready'));
    postHost({ cmd: 'check_hotkey_health' });
    postHost({ cmd: 'check_plugin_updates', sources: cfg.plugin_registries?.length ? cfg.plugin_registries : ['registry/index.json'] });
    if (init.initial_route) applyInitialRoute(init.initial_route);
    const g = window as unknown as Record<string, unknown>;
    g.__TOMOYO_NAVIGATE_ROUTE__ = applyInitialRoute;
    requestAnimationFrame(() => postHost({ cmd: 'window_ready' }));

    const unsub = subscribeHost((data) => dispatchSettingsHostEvent(data, {
      getCfg: () => cfg, setCfg: (c) => (cfg = c), getLang: () => lang, getInit: () => init,
      getLogSource: () => logSource, getPlugins: () => plugins, setPlugins: (p) => (plugins = p),
      getSecretsStatus: () => secretsStatus, setSecretsStatus: (s) => (secretsStatus = s),
      getToastWarn: () => toastWarn, setToast, scheduleSave, fetchStore,
      setHotkeyHealth: (h) => (hotkeyHealth = h), setAuditingHotkeys: (v) => (auditingHotkeys = v),
      setHotkeyAudit: (r) => (hotkeyAudit = r), setProbingSpec: (v) => (probingSpec = v),
      setProbeResult: (r) => (probeResult = r), setFolderErr: (e) => (folderErr = e),
      setStoreLoading: (v) => (storeLoading = v), setStoreItems: (items) => (storeItems = items),
      setStoreMeta: (m) => (storeMeta = m), setStoreStatus: (s) => (storeStatus = s),
      setStoreDetailLoading: (v) => (storeDetailLoading = v), setStoreDetail: (d) => (storeDetail = d),
      setCheckingPluginHealth: (v) => (checkingPluginHealth = v), setPluginHealth: (h) => (pluginHealth = h),
      updateInstalling: (fn) => (installingIds = fn(installingIds)),
      updateInstallErrors: (patch) => (installErrors = { ...installErrors, ...patch }),
      setLogMeta: (m) => (logMeta = m), setLogContent: (c) => (logContent = c),
      setFlows: (f) => (flows = f), setSnippets: (s) => (snippets = s),
      setMcpServers: (m) => (mcpServers = m), setProbingMcp: (s) => (probingMcp = s),
      setMcpProbe: (r) => (mcpProbe = r), setDryRes: (d) => (dryRes = d),
      setSyncDir: (d) => (syncDir = d), setConfigPath: (p) => (configPath = p),
      getInstallProgress: () => installProgress, setInstallProgress: (p) => (installProgress = p),
      handleUpdateStatus: (nextSt) => {
        const finish = () => {
          checkingUpdates = false; updateStatus = nextSt; updatePulse = true;
          setTimeout(() => { updatePulse = false; }, 750);
          if (manualUpdateCheck && nextSt) {
            manualUpdateCheck = false;
            if (nextSt.state === 'up_to_date') setToast(lang === 'en' ? `✓ Up to date (v${nextSt.current || init.version})` : `✓ 已核验：当前已是最新版本 v${nextSt.current || init.version}`);
            else if (nextSt.state === 'available' && nextSt.release) setToast(lang === 'en' ? `↑ New release v${nextSt.release.version} available` : `↑ 发现新版本 v${nextSt.release.version}`);
            else if (nextSt.state === 'error') setToast(`✗ ${nextSt.message || '检查更新失败'}`, true);
          }
          if (nextSt?.state === 'available' && nextSt.release?.download_url && cfg.update.auto_install && (!installProgress || installProgress.done)) {
            installRelease(nextSt.release);
          }
        };
        const remain = (manualUpdateCheck ? 480 : 0) - (Date.now() - checkStartedAt);
        if (remain > 0) checkTimer = setTimeout(finish, remain); else finish();
      },
    }));

    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      if (activeTab === 'plugins' && subPlugins === 'installed' && expandedPlugin) expandedPlugin = null;
      else postHost({ cmd: 'close' });
    };
    window.addEventListener('keydown', onKey);
    return () => { unsub(); if (checkTimer) clearTimeout(checkTimer); window.removeEventListener('keydown', onKey); delete g.__TOMOYO_NAVIGATE_ROUTE__; };
  });
</script>

<div class="window-frame">
  {#if init.frameless !== false}<SettingsTitlebar {lang} />{/if}
  <div class="shell">
  <SettingsSidebar {lang} {activeTab} conflictCount={conflictSlots.length} {pluginUpdateCount} onSelectTab={(id) => { if (id === 'plugins' && activeTab === 'plugins') expandedPlugin = null; switchTab(id); }} onApplyHit={applySearchHit} />

  <main class="main">
    <div class="scroll">
      <div class="container">
        {#if activeTab === 'core'}
          <div class="subbar">
            <Segmented value={subCore} options={[{ value: 'general', label: tr(lang, 'nav_general') }, { value: 'appearance', label: tr(lang, 'nav_appearance') }]} onchange={(v) => (subCore = v)} />
          </div>
          {#if subCore === 'general'}
            <GeneralTab {cfg} {lang} platform={init.platform} {autostart} {syncDir} hotkeyStatus={hotkeyHealth.main} {onLanguageChange} {onAutostartChange} onJumpDoctor={() => switchTab('hotkeys')} onSave={scheduleSave} />
          {:else}
            <AppearanceTab bind:cfg {lang} {systemFonts} onFontsUpdated={(list) => (systemFonts = list)} {onThemePick} onSave={scheduleSave} />
          {/if}
        {:else if activeTab === 'search'}
          <div class="subbar">
            <Segmented value={subSearch} options={[{ value: 'indexing', label: lang === 'en' ? 'Apps & Filters' : '应用与标签' }, { value: 'web', label: tr(lang, 'nav_web') }]} onchange={(v) => (subSearch = v)} />
          </div>
          {#if subSearch === 'indexing'}
            <SearchClipTab {cfg} {lang} {folderErr} {onUpdateFilters} onSave={scheduleSave} />
          {:else}
            <WebSearchTab {cfg} {lang} onSave={scheduleSave} />
          {/if}
        {:else if activeTab === 'hotkeys'}
          <HotkeysTab {cfg} {lang} runningApps={init.running_apps} health={hotkeyHealth} audit={hotkeyAudit} auditing={auditingHotkeys} {probingSpec} {probeResult} onRunAudit={runHotkeyAudit} onProbe={probeHotkeyOwner} onApplyFreeKey={applyFreeKey} {onToggleOverride} {onUpdateAvoidance} />
        {:else if activeTab === 'flows'}
          <div class="subbar"><Segmented value={subFlows} options={[{ value: 'flows', label: lang === 'en' ? 'Action Flows' : '工作流管道' }, { value: 'snippets', label: lang === 'en' ? 'Snippets (snip)' : '短语模板库' }, { value: 'mcp', label: lang === 'en' ? 'MCP Tools' : 'MCP 服务' }]} onchange={(v) => (subFlows = v)} /></div>
          <FlowsTab {lang} sub={subFlows} {flows} flowsPath={init.flows_path || ''} {snippets} snippetsPath={init.snippets_path || ''} {dryRes} {mcpServers} mcpPath={init.mcp_path || ''} {probingMcp} {mcpProbe} {onSaveFlows} {onSaveSnippets} {onSaveMcp} {onProbeMcp} />
        {:else if activeTab === 'plugins'}
          {#if !(subPlugins === 'installed' && expandedPlugin)}
            <div class="subbar">
              <Segmented value={subPlugins} options={[{ value: 'installed', label: lang === 'en' ? 'Modules & Plugins' : '已安装与插件设置' }, { value: 'store', label: tr(lang, 'nav_store') }]} onchange={(v) => { subPlugins = v; if (v === 'store' && !storeLoaded) { storeLoaded = true; fetchStore(); } }} />
            </div>
          {/if}
          {#if subPlugins === 'installed'}
            <PluginsTab {cfg} {lang} {plugins} officialIcons={init.official_icons || {}} {configPath} pluginsDir={init.plugins_dir} {secretsStatus} {hotkeyHealth} expandedId={expandedPlugin} healthReport={pluginHealth} checkingHealth={checkingPluginHealth} onCheckHealth={checkPluginHealth} onToggleExpand={(id) => (expandedPlugin = id)} {onTogglePlugin} {onUpdatePluginConfig} {onResetPluginConfig} onJumpHotkeys={() => switchTab('hotkeys')} />
          {:else}
            <StoreTab {lang} items={storeItems} installedIds={plugins.map((p) => p.id)} meta={storeMeta} statusText={storeStatus} loading={storeLoading} detail={storeDetail} detailLoading={storeDetailLoading} {installingIds} {installErrors} onQuery={fetchStore} onInspectDetail={inspectStoreDetail} onCloseDetail={() => (storeDetail = null)} onInstall={(p) => runStoreInstall(p.id, p.source, p.sha256)} onInstallManual={(u, s) => runStoreInstall('', u, s)} onPickLocalZip={() => postHost({ cmd: 'pick_plugin_package' })} onDismissError={(k) => (installErrors = { ...installErrors, [k]: '' })} />
          {/if}
        {:else if activeTab === 'system'}
          <div class="subbar">
            <Segmented value={subSystem} options={[{ value: 'updates', label: tr(lang, 'nav_updates') }, { value: 'logs', label: tr(lang, 'nav_logs') }]} onchange={(v) => { subSystem = v; if (v === 'logs') refreshLogs(); }} />
          </div>
          {#if subSystem === 'updates'}
            <UpdatesTab {cfg} {lang} version={init.version} {updateStatus} checking={checkingUpdates} pulse={updatePulse} {installProgress} onCheckNow={() => checkUpdatesNow(true)} onInstall={installRelease} onSave={scheduleSave} />
          {:else}
            <LogsTab {lang} source={logSource} errorsOnly={logErrorsOnly} content={logContent} metaLine={logMeta} onSourceChange={(s) => { logSource = s; refreshLogs(); }} onErrorsOnlyChange={(v) => { logErrorsOnly = v; refreshLogs(); }} onRefresh={refreshLogs} />
          {/if}
        {/if}
      </div>
    </div>

    <footer class="bottom-bar">
      {#if conflictSlots.length > 0}
        {@const c0 = conflictSlots[0]!}
        <button id="toast" type="button" class="conflict-bar-btn" onclick={jumpToHotkeyConflict}>
          ⚠ {conflictSlots.length === 1
            ? (lang === 'en' ? `${c0.label} ${c0.st?.spec} conflict · Click to fix →` : `${c0.label}快捷键 ${c0.st?.spec} 冲突 · 点击定位 →`)
            : (lang === 'en' ? `${conflictSlots.length} hotkey conflicts (${c0.label} ${c0.st?.spec}) · Click to fix →` : `${conflictSlots.length} 项快捷键冲突（${c0.label} ${c0.st?.spec} 等）· 点击修复 →`)}
        </button>
      {:else}
        <span id="toast" class="toast {toastWarn ? 'is-warn' : ''}">{toastMsg}</span>
      {/if}
      <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'close' })}>{tr(lang, 'btn_close')}</Button>
    </footer>
  </main>
  </div>
</div>

