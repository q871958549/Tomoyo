<script lang="ts">
  import { onMount } from 'svelte';
  import { hydrateSettingsInit, resetPluginConfigFields } from '../../lib/defaults';
  import { assignCoreHotkeyWithSwap, type CoreHotkeySlot } from '../../lib/hotkeys';
  import { applyThemeClass, applyTypographyFont, installErrorTelemetry, postHost, subscribeHost } from '../../lib/ipc';
  import { OFFICIAL_REPO, tr, type Lang } from '../../lib/i18n';
  import { computeDisabledPlugins, dispatchSettingsHostEvent, isEditableKeyTarget, patchSuperPanelConfig, resolveInitialRoutePlan, syncCaptureToolHotkeys } from '../../lib/settingsOps';
  import { formatSearchHitPath, searchSettingsEntries, type SettingSearchEntry } from '../../lib/settings_search';
  import type { CaptureToolHotkeys, CustomFilterTab, HotkeyAuditReport, HotkeyHealthReport, LiveProbeResult, McpProbeResult, McpServerEntry, ReleaseInfo, SnippetEntry, TomoyoConfig, UpdateStatus, WorkflowDef } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte'; import Input from '../../lib/ui/Input.svelte'; import Segmented from '../../lib/ui/Segmented.svelte';
  import AppearanceTab from './AppearanceTab.svelte'; import FlowsTab from './FlowsTab.svelte'; import GeneralTab from './GeneralTab.svelte';
  import HotkeysTab from './HotkeysTab.svelte'; import LogsTab from './LogsTab.svelte'; import PluginsTab from './PluginsTab.svelte';
  import SearchClipTab from './SearchClipTab.svelte'; import SettingsSidebar, { type SettingsTabId } from './SettingsSidebar.svelte'; import SettingsTitlebar from './SettingsTitlebar.svelte';
  import StoreTab, { type StoreItem, type StorePageMeta, type StoreQueryParams } from './StoreTab.svelte'; import UpdatesTab from './UpdatesTab.svelte'; import WebSearchTab from './WebSearchTab.svelte';

  const init = hydrateSettingsInit();

  let cfg = $state<TomoyoConfig>(init.config), autostart = $state(init.autostart);
  let syncDir = $state(init.sync_dir || ''), systemFonts = $state<string[]>(init.system_fonts || []), configPath = $state(init.config_path || '');
  let plugins = $state(init.plugins), flows = $state<WorkflowDef[]>(init.flows || []), snippets = $state<SnippetEntry[]>(init.snippets || []);
  let mcpServers = $state<McpServerEntry[]>(init.mcp_servers || []), probingMcp = $state(''), mcpProbe = $state<McpProbeResult | null>(null);
  let dryRes = $state<Record<string, unknown> | null>(null);
  let pluginUpdateCount = $derived(plugins.filter((p) => p.update_available).length);
  let secretsStatus = $state(init.secrets_status), hotkeyHealth = $state<HotkeyHealthReport>(init.hotkey_health || {});
  let activeTab = $state<SettingsTabId>('core'), subCore = $state('general'), subSearch = $state('indexing');
  let subFlows = $state('flows'), subPlugins = $state('installed'), subSystem = $state('updates');
  let expandedPlugin = $state<string | null>(null), toastMsg = $state(''), toastWarn = $state(false), folderErr = $state('');

  let searchQuery = $state(''), searchIdx = $state(0), searchInputEl = $state<HTMLInputElement | undefined>(undefined);
  let searchHits = $derived(searchSettingsEntries(searchQuery, 8));
  let hotkeyAudit = $state<HotkeyAuditReport | null>(null), auditingHotkeys = $state(false);
  let probingSpec = $state(''), probeResult = $state<LiveProbeResult | null>(null);

  let storeLoaded = $state(false), storeLoading = $state(false), storeItems = $state<StoreItem[]>([]);
  let storeMeta = $state<StorePageMeta>({ total: 0, catalogTotal: 0, page: 1, totalPages: 1, categoryCounts: {} });
  let storeStatus = $state(''), storeDetail = $state<StoreItem | null>(null), storeDetailLoading = $state(false);
  let pluginHealth = $state<Record<string, unknown> | null>(null), checkingPluginHealth = $state(false);
  let logSource = $state('tomoyo.log'), logErrorsOnly = $state(false), logContent = $state(''), logMeta = $state('');
  let updateStatus = $state<UpdateStatus | null>(init.cached_update ?? null), checkingUpdates = $state(false), updatePulse = $state(false), updatesCheckedOnce = $state(false);
  let checkStartedAt = 0, manualUpdateCheck = false, checkTimer: ReturnType<typeof setTimeout> | null = null;
  let installProgress = $state<{ percent: number; message: string; done?: boolean; ok?: boolean } | null>(null);
  let installingIds = $state<string[]>([]), installErrors = $state<Record<string, string>>({});

  let lang = $derived<Lang>(cfg.language === 'en' ? 'en' : 'zh');
  $effect(() => { applyTypographyFont(cfg.typography?.font_family, systemFonts); });
  let saveTimer: ReturnType<typeof setTimeout> | null = null, hkTimer: ReturnType<typeof setTimeout> | null = null;

  function queueHkRefresh(withAudit = false) {
    if (hkTimer) clearTimeout(hkTimer);
    hkTimer = setTimeout(() => { postHost({ cmd: 'check_hotkey_health' }); if (withAudit) runHotkeyAudit(); }, 260);
  }

  let conflictSlots = $derived.by(() => {
    const out: Array<{ label: string; st: typeof hotkeyHealth.main }> = [{ label: lang === 'en' ? 'Launcher' : '主启动器', st: hotkeyHealth.main }];
    for (const [k, st] of Object.entries(hotkeyHealth.plugins || {})) {
      const [pid, hkId] = k.split(':'), pName = plugins.find((p) => p.id.toLowerCase() === pid)?.name || pid;
      out.push({ label: `${pName}${hkId ? ` (${hkId})` : ''}`, st });
    }
    return out.filter((e) => e.st && !e.st.disabled && !e.st.ok && e.st.spec);
  });

  function setToast(msg: string, warn = false) { toastMsg = msg; toastWarn = warn; }
  function saveNow() { postHost({ cmd: 'save_settings', config: $state.snapshot(cfg), autostart }); setToast(`✓ ${tr(lang, 'toast_saved')} · ${new Date().toLocaleTimeString()}`); }
  function scheduleSave(delayMs = 0) { if (saveTimer) clearTimeout(saveTimer); if (delayMs <= 0) saveNow(); else saveTimer = setTimeout(saveNow, delayMs); }
  function runHotkeyAudit() { auditingHotkeys = true; postHost({ cmd: 'audit_hotkeys' }); }
  function probeHotkeyOwner(spec: string) { probingSpec = spec; probeResult = null; postHost({ cmd: 'probe_hotkey_owner', spec }); }
  function onToggleOverride(v: boolean) { cfg.override_conflict_hotkeys = v; scheduleSave(0); queueHkRefresh(true); }
  function onUpdateFilters(hidden: string[], custom: CustomFilterTab[], layout?: string) {
    cfg.hidden_builtin_filters = hidden; cfg.custom_filters = custom;
    if (layout) cfg.filter_bar_layout = layout;
    scheduleSave(0);
  }
  function onUpdateAvoidance(fullscreen: boolean, excluded: string[], localToggle?: string, taskbarRestore?: boolean) {
    cfg.suspend_hotkeys_in_fullscreen = fullscreen; cfg.hotkey_excluded_apps = excluded;
    if (localToggle !== undefined) cfg.hotkey_local_toggle = localToggle;
    if (taskbarRestore !== undefined) cfg.hotkey_yield_taskbar_restore = taskbarRestore;
    scheduleSave(0);
  }
  function onUpdateSuperPanel(patch: Partial<NonNullable<TomoyoConfig['super_panel']>>) {
    cfg.super_panel = patchSuperPanelConfig(cfg, patch); scheduleSave(0);
    if (patch.hotkey !== undefined || patch.enabled !== undefined) queueHkRefresh(activeTab === 'hotkeys');
  }
  function onUpdateCaptureTools(nextTools: CaptureToolHotkeys, resetPluginBag = false) {
    syncCaptureToolHotkeys(cfg, nextTools, resetPluginBag); scheduleSave(0);
  }
  function onUpdatePluginConfig(hotkeys: Record<string, string>, settings: Record<string, Record<string, string | number | boolean>>, displayModes?: Record<string, string>) {
    const hkChanged = cfg.plugin_hotkeys !== hotkeys;
    cfg.plugin_hotkeys = hotkeys; cfg.plugin_settings = settings;
    if (displayModes !== undefined) { cfg.plugin_display_modes = displayModes; scheduleSave(0); }
    else if (hkChanged) { scheduleSave(0); queueHkRefresh(activeTab === 'hotkeys'); }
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
    scheduleSave(0); queueHkRefresh(false);
  }
  function applyFreeKey(slot: CoreHotkeySlot, key: string) {
    const swapped = assignCoreHotkeyWithSwap(cfg, slot, key, { main: true, clipboard: false, translate: false, capture: false, pin: false, ocr: false, record: false });
    scheduleSave(0);
    if (swapped) setToast(lang === 'en' ? '✓ Updated & swapped duplicate key' : '✓ 已生效并自动互换重复键位');
    queueHkRefresh(true);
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
    searchQuery = ''; searchIdx = 0;
    if (hit.sub) {
      if (hit.tab === 'core') subCore = hit.sub;
      else if (hit.tab === 'search') subSearch = hit.sub;
      else if (hit.tab === 'flows') subFlows = hit.sub;
      else if (hit.tab === 'plugins') subPlugins = hit.sub;
      else if (hit.tab === 'system') subSystem = hit.sub;
    }
    if (hit.tab === 'plugins') {
      const m = hit.pluginId ? plugins.find((p) => p.id.toLowerCase() === hit.pluginId!.toLowerCase()) : null;
      expandedPlugin = m ? m.id : null;
    }
    switchTab(hit.tab);
    document.querySelector('.scroll')?.scrollTo?.(0, 0);
  }

  function onSearchKeyDown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' && searchHits.length) { e.preventDefault(); searchIdx = (searchIdx + 1) % searchHits.length; }
    else if (e.key === 'ArrowUp' && searchHits.length) { e.preventDefault(); searchIdx = (searchIdx - 1 + searchHits.length) % searchHits.length; }
    else if (e.key === 'Enter' && searchHits.length) { e.preventDefault(); applySearchHit(searchHits[searchIdx] ?? searchHits[0]!); }
    else if (e.key === 'Escape') {
      if (searchQuery) { e.preventDefault(); e.stopPropagation(); searchQuery = ''; searchIdx = 0; } else searchInputEl?.blur();
    }
  }

  function applyInitialRoute(route: string) {
    const plan = resolveInitialRoutePlan(route, plugins, lang);
    if (!plan) return;
    if (plan.subSearch) subSearch = plan.subSearch;
    if (plan.subFlows) subFlows = plan.subFlows;
    if (plan.subPlugins) subPlugins = plan.subPlugins;
    if (plan.subSystem) subSystem = plan.subSystem;
    if (plan.expandedPlugin !== undefined) expandedPlugin = plan.expandedPlugin;
    if (plan.searchCatalogQuery) { storeLoaded = true; fetchStore({ query: plan.searchCatalogQuery, category: 'all', runtime: 'all', sort: 'default', page: 1 }); }
    if (plan.warnToast) setToast(plan.warnToast, true);
    switchTab(plan.tab);
    if (plan.scrollTop) document.querySelector('.scroll')?.scrollTo?.(0, 0);
  }

  function fetchStore(p?: StoreQueryParams) {
    storeLoading = true;
    postHost({
      cmd: 'fetch_store', sources: cfg.plugin_registries?.length ? cfg.plugin_registries : ['registry/index.json'],
      query: p?.query || '', category: p?.category || 'all', runtime: p?.runtime || 'all',
      sort: p?.sort || 'default', page: p?.page || 1, page_size: 24, force_refresh: !!p?.force_refresh,
    });
  }
  function inspectStoreDetail(pluginId: string) {
    storeDetailLoading = true; storeDetail = null;
    postHost({ cmd: 'fetch_plugin_detail', plugin_id: pluginId, sources: cfg.plugin_registries?.length ? cfg.plugin_registries : ['registry/index.json'] });
  }
  function runStoreInstall(id: string, source: string, sha256: string) {
    const k = id || '__manual__'; installErrors = { ...installErrors, [k]: '' };
    if (!installingIds.includes(k)) installingIds = [...installingIds, k];
    postHost({ cmd: 'install_plugin', plugin_id: id, source, sha256 });
  }
  function checkPluginHealth() { checkingPluginHealth = true; postHost({ cmd: 'check_plugin_health', sources: cfg.plugin_registries?.length ? cfg.plugin_registries : ['registry/index.json'] }); }
  function refreshLogs() { postHost({ cmd: 'read_logs', source: logSource, errors_only: logErrorsOnly }); }
  function checkUpdatesNow(manual = true) {
    if (checkTimer) { clearTimeout(checkTimer); checkTimer = null; }
    checkingUpdates = true; checkStartedAt = Date.now(); manualUpdateCheck = manual;
    postHost({ cmd: 'check_updates', repo: cfg.update.repo || OFFICIAL_REPO });
  }
  function installRelease(rel: ReleaseInfo) {
    installProgress = { percent: 4, message: lang === 'en' ? 'Downloading & verifying…' : '正在下载并校验安装包…' };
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
            if (nextSt.state === 'up_to_date') setToast(lang === 'en' ? `✓ Up to date (v${nextSt.current || init.version})` : `✓ 当前已是最新版本 v${nextSt.current || init.version}`);
            else if (nextSt.state === 'available' && nextSt.release) setToast(lang === 'en' ? `↑ New release v${nextSt.release.version}` : `↑ 发现新版本 v${nextSt.release.version}`);
            else if (nextSt.state === 'error') setToast(`✗ ${nextSt.message || '检查更新失败'}`, true);
          }
          if (nextSt?.state === 'available' && nextSt.release?.download_url && cfg.update.auto_install && (!installProgress || installProgress.done)) installRelease(nextSt.release);
        };
        const remain = (manualUpdateCheck ? 480 : 0) - (Date.now() - checkStartedAt);
        if (remain > 0) checkTimer = setTimeout(finish, remain); else finish();
      },
    }));

    const onKey = (e: KeyboardEvent) => {
      if (!e.defaultPrevented && !isEditableKeyTarget(e.target)) {
        if ((e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey) || ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'f')) {
          e.preventDefault(); searchInputEl?.focus(); searchInputEl?.select(); return;
        }
      }
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      if (searchQuery.trim()) { e.preventDefault(); searchQuery = ''; searchIdx = 0; }
      else if (activeTab === 'plugins' && subPlugins === 'installed' && expandedPlugin) expandedPlugin = null;
      else postHost({ cmd: 'close' });
    };
    const onDown = (e: MouseEvent) => {
      if (searchQuery && !(e.target as HTMLElement | null)?.closest?.('[data-settings-search]')) { searchQuery = ''; searchIdx = 0; }
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mousedown', onDown);
    return () => {
      unsub();
      if (checkTimer) clearTimeout(checkTimer);
      if (saveTimer) clearTimeout(saveTimer);
      if (hkTimer) clearTimeout(hkTimer);
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mousedown', onDown);
      delete g.__TOMOYO_NAVIGATE_ROUTE__;
    };
  });
</script>

{#snippet subSeg(val: string, opts: Array<{ value: string; label: string }>, fn: (v: string) => void)}
  <div class="subbar"><Segmented value={val} options={opts} onchange={fn} /></div>
{/snippet}

<div class="window-frame">
  {#if init.frameless !== false}<SettingsTitlebar {lang} />{/if}
  <div class="shell">
  <SettingsSidebar {lang} {activeTab} conflictCount={conflictSlots.length} {pluginUpdateCount} onSelectTab={(id) => { if (id === 'plugins' && activeTab === 'plugins') expandedPlugin = null; switchTab(id); }} />

  <main class="main">
    <div class="scroll">
      <div class="container">
        <div class="side-search" style="margin-bottom:14px" data-settings-search>
          <Input bind:inputEl={searchInputEl} bind:value={searchQuery} type="search" size="sm" placeholder={lang === 'en' ? 'Search settings, hotkeys, plugins… (/ or Ctrl+F)' : '搜索全部设置项、快捷键、插件…（按 / 或 Ctrl+F 直达）'} oninput={() => (searchIdx = 0)} onkeydown={onSearchKeyDown} />
          {#if searchQuery.trim()}
            <div class="hit-pop" role="listbox">
              {#if searchHits.length === 0}
                <div class="t-desc" style="padding:8px 10px">{lang === 'en' ? 'No matching settings' : '未找到匹配的设置项'}</div>
              {:else}
                {#each searchHits as hit, idx (hit.id)}
                  <button type="button" role="option" aria-selected={idx === searchIdx} data-search-hit={hit.id} class="hit-item {idx === searchIdx ? 'is-sel' : ''}" onmouseenter={() => (searchIdx = idx)} onclick={() => applySearchHit(hit)}>
                    <span>{lang === 'en' ? hit.en : hit.zh}</span>
                    <span class="t-pill">{formatSearchHitPath(hit, lang)}</span>
                  </button>
                {/each}
              {/if}
            </div>
          {/if}
        </div>

        {#if activeTab === 'core'}
          {@render subSeg(subCore, [{ value: 'general', label: tr(lang, 'nav_general') }, { value: 'appearance', label: tr(lang, 'nav_appearance') }], (v) => (subCore = v))}
          {#if subCore === 'general'}
            <GeneralTab {cfg} {lang} platform={init.platform} {autostart} {syncDir} hotkeyStatus={hotkeyHealth.main} {onLanguageChange} {onAutostartChange} onJumpDoctor={() => switchTab('hotkeys')} onSave={scheduleSave} />
          {:else}
            <AppearanceTab bind:cfg {lang} {systemFonts} onFontsUpdated={(list) => (systemFonts = list)} {onThemePick} onSave={scheduleSave} />
          {/if}
        {:else if activeTab === 'search'}
          {@render subSeg(subSearch, [{ value: 'indexing', label: lang === 'en' ? 'Apps & Filters' : '应用与标签' }, { value: 'web', label: tr(lang, 'nav_web') }], (v) => (subSearch = v))}
          {#if subSearch === 'indexing'}
            <SearchClipTab {cfg} {lang} {folderErr} {onUpdateFilters} onSave={scheduleSave} />
          {:else}
            <WebSearchTab {cfg} {lang} onSave={scheduleSave} />
          {/if}
        {:else if activeTab === 'hotkeys'}
          <HotkeysTab {cfg} {lang} platform={init.platform} {plugins} {flows} runningApps={init.running_apps} health={hotkeyHealth} audit={hotkeyAudit} auditing={auditingHotkeys} {probingSpec} {probeResult} onRunAudit={runHotkeyAudit} onProbe={probeHotkeyOwner} onApplyFreeKey={applyFreeKey} {onToggleOverride} {onUpdateAvoidance} {onUpdateSuperPanel} {onUpdatePluginConfig} {onSaveFlows} {onUpdateCaptureTools} onJumpFlows={() => { subFlows = 'flows'; switchTab('flows'); }} />
        {:else if activeTab === 'flows'}
          {@render subSeg(subFlows, [{ value: 'flows', label: lang === 'en' ? 'Action Flows' : '工作流管道' }, { value: 'snippets', label: lang === 'en' ? 'Snippets (snip)' : '短语模板库' }, { value: 'mcp', label: lang === 'en' ? 'MCP Tools' : 'MCP 服务' }], (v) => (subFlows = v))}
          <FlowsTab {lang} sub={subFlows} {flows} flowsPath={init.flows_path || ''} {snippets} snippetsPath={init.snippets_path || ''} {dryRes} {mcpServers} mcpPath={init.mcp_path || ''} {probingMcp} {mcpProbe} {onSaveFlows} {onSaveSnippets} {onSaveMcp} {onProbeMcp} />
        {:else if activeTab === 'plugins'}
          {#if !(subPlugins === 'installed' && expandedPlugin)}
            {@render subSeg(subPlugins, [{ value: 'installed', label: lang === 'en' ? 'Modules & Plugins' : '已安装与插件设置' }, { value: 'store', label: tr(lang, 'nav_store') }], (v) => { subPlugins = v; if (v === 'store' && !storeLoaded) { storeLoaded = true; fetchStore(); } })}
          {/if}
          {#if subPlugins === 'installed'}
            <PluginsTab {cfg} {lang} {plugins} officialIcons={init.official_icons || {}} {configPath} pluginsDir={init.plugins_dir} {secretsStatus} {hotkeyHealth} expandedId={expandedPlugin} healthReport={pluginHealth} checkingHealth={checkingPluginHealth} onCheckHealth={checkPluginHealth} onToggleExpand={(id) => (expandedPlugin = id)} {onTogglePlugin} {onUpdatePluginConfig} {onResetPluginConfig} onJumpHotkeys={() => switchTab('hotkeys')} />
          {:else}
            <StoreTab {lang} items={storeItems} installedIds={plugins.map((p) => p.id)} meta={storeMeta} statusText={storeStatus} loading={storeLoading} detail={storeDetail} detailLoading={storeDetailLoading} {installingIds} {installErrors} onQuery={fetchStore} onInspectDetail={inspectStoreDetail} onCloseDetail={() => (storeDetail = null)} onInstall={(p) => runStoreInstall(p.id, p.source, p.sha256)} onInstallManual={(u, s) => runStoreInstall('', u, s)} onPickLocalZip={() => postHost({ cmd: 'pick_plugin_package' })} onDismissError={(k) => (installErrors = { ...installErrors, [k]: '' })} />
          {/if}
        {:else if activeTab === 'system'}
          {@render subSeg(subSystem, [{ value: 'updates', label: tr(lang, 'nav_updates') }, { value: 'logs', label: tr(lang, 'nav_logs') }], (v) => { subSystem = v; if (v === 'logs') refreshLogs(); })}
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
        <button id="toast" type="button" class="conflict-bar-btn" onclick={() => switchTab('hotkeys')}>
          ⚠ {conflictSlots.length === 1
            ? (lang === 'en' ? `${c0.label} ${c0.st?.spec} conflict · Fix →` : `${c0.label}快捷键 ${c0.st?.spec} 冲突 · 点击定位 →`)
            : (lang === 'en' ? `${conflictSlots.length} conflicts (${c0.label} ${c0.st?.spec}) · Fix →` : `${conflictSlots.length} 项快捷键冲突（${c0.label} ${c0.st?.spec} 等）· 点击修复 →`)}
        </button>
      {:else}
        <span id="toast" class="toast {toastWarn ? 'is-warn' : ''}">{toastMsg}</span>
      {/if}
      <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'close' })}>{tr(lang, 'btn_close')}</Button>
    </footer>
  </main>
  </div>
</div>

<style>
  :global(.adv-details) { padding: 0; overflow: hidden; }
  :global(.adv-sum) { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 10px 16px; cursor: pointer; font-size: 13px; font-weight: 600; list-style: none; }
  :global(.adv-sum::-webkit-details-marker) { display: none; }
  :global(.adv-sum::before) { content: "▸"; color: var(--muted); } :global(details[open] > .adv-sum::before) { content: "▾"; color: var(--accent); }
  :global(.adv-sum-left) { display: flex; align-items: center; gap: 7px; flex: 1; } :global(.adv-body) { padding: 12px 16px; border-top: 1px solid var(--border); }
  :global(.adv-sub) { border: 1px solid var(--border); border-radius: 9px; background: var(--canvas); } :global(.adv-sub > .adv-sum) { padding: 8px 12px; font-size: 12.5px; font-weight: 500; }
  :global(.side-search .hit-item), :global(.cap-cell) { display: flex; align-items: center; justify-content: space-between; gap: 8px; } :global(.side-search .hit-item.is-sel) { background: var(--accent-soft); color: var(--accent); }
  :global(.cap-grid) { display: grid; grid-template-columns: 1fr 1fr; gap: 6px 10px; } :global(.cap-cell) { padding: 4px 8px; border-radius: 7px; border: 1px solid var(--border); background: var(--surface); }
  :global(.cap-inp) { width: 70px; height: 24px; text-align: center; border-radius: 5px; border: 1px solid var(--border-strong); background: var(--canvas); font: 600 11.5px var(--font-mono); outline: none; }
</style>
