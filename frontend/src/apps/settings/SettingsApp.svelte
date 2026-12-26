<script lang="ts">
  import { onMount } from 'svelte';
  import tomoyoLogo from '../../assets/tomoyo-logo.png';
  import { hydrateSettingsInit, resetPluginConfigFields } from '../../lib/defaults';
  import { assignCoreHotkeyWithSwap, type CoreHotkeySlot } from '../../lib/hotkeys';
  import { applyThemeClass, applyTypographyFont, installErrorTelemetry, postHost, subscribeHost } from '../../lib/ipc';
  import { OFFICIAL_REPO, tr, type Lang } from '../../lib/i18n';
  import { computeDisabledPlugins, createSettingsState, dispatchSettingsHostEvent, isEditableKeyTarget, patchSuperPanelConfig, resolveInitialRoutePlan, syncCaptureToolHotkeys } from '../../lib/settingsOps';
  import { formatSearchHitPath, searchSettingsEntries, type SettingSearchEntry, type SettingsTabId } from '../../lib/settings_search';
  import type { CaptureToolHotkeys, CustomFilterTab, McpServerEntry, ReleaseInfo, SnippetEntry, TomoyoConfig, UpdateStatus, WorkflowDef } from '../../lib/types';
  import Icon from '../../lib/ui/Icon.svelte'; import type { IconName } from '../../lib/ui/iconNodes';
  import Input from '../../lib/ui/Input.svelte'; import Segmented from '../../lib/ui/Segmented.svelte';
  import AppearanceTab from './AppearanceTab.svelte'; import FlowsTab from './FlowsTab.svelte'; import GeneralTab from './GeneralTab.svelte';
  import HotkeysTab from './HotkeysTab.svelte'; import LogsTab from './LogsTab.svelte'; import PluginsTab from './PluginsTab.svelte';
  import SearchClipTab from './SearchClipTab.svelte'; import StoreTab, { type StoreQueryParams } from './StoreTab.svelte';
  import UpdatesTab from './UpdatesTab.svelte'; import WebSearchTab from './WebSearchTab.svelte';

  const NAV_ITEMS: Array<{ id: SettingsTabId; key: string; icon: IconName }> = [
    { id: 'core', key: 'nav_core', icon: 'SlidersHorizontal' },
    { id: 'search', key: 'nav_search', icon: 'Search' },
    { id: 'hotkeys', key: 'nav_hotkeys', icon: 'Keyboard' },
    { id: 'flows', key: 'nav_flows', icon: 'Workflow' },
    { id: 'plugins', key: 'nav_plugins', icon: 'Package' },
    { id: 'system', key: 'nav_system', icon: 'RefreshCw' },
  ];

  const init = hydrateSettingsInit();
  let st = $state(createSettingsState(init));
  let activeTab = $state<SettingsTabId>('core'), subCore = $state('general'), subSearch = $state('indexing');
  let subFlows = $state('flows'), subPlugins = $state('installed'), subSystem = $state('updates');
  let expandedPlugin = $state<string | null>(null);
  let searchQuery = $state(''), searchIdx = $state(0), searchInputEl = $state<HTMLInputElement | undefined>(undefined);
  let searchHits = $derived(searchSettingsEntries(searchQuery, 8));
  let pluginUpdateCount = $derived(st.plugins.filter((p) => p.update_available).length);
  let lang = $derived<Lang>(st.cfg.language === 'en' ? 'en' : 'zh');
  let checkStartedAt = 0, manualUpdateCheck = false, checkTimer: ReturnType<typeof setTimeout> | null = null;
  let saveTimer: ReturnType<typeof setTimeout> | null = null, hkTimer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => { applyTypographyFont(st.cfg.typography?.font_family, st.systemFonts); });

  function queueHkRefresh(withAudit = false) {
    if (hkTimer) clearTimeout(hkTimer);
    hkTimer = setTimeout(() => { postHost({ cmd: 'check_hotkey_health' }); if (withAudit) runHotkeyAudit(); }, 260);
  }

  let conflictSlots = $derived.by(() => {
    const out: Array<{ label: string; st: typeof st.hotkeyHealth.main }> = [{ label: lang === 'en' ? 'Launcher' : '主启动器', st: st.hotkeyHealth.main }];
    for (const [k, s] of Object.entries(st.hotkeyHealth.plugins || {})) {
      const [pid, hkId] = k.split(':'), pName = st.plugins.find((p) => p.id.toLowerCase() === pid)?.name || pid;
      out.push({ label: `${pName}${hkId ? ` (${hkId})` : ''}`, st: s });
    }
    return out.filter((e) => e.st && !e.st.disabled && !e.st.ok && e.st.spec);
  });

  const setToast = (msg: string, warn = false) => { st.toastMsg = msg; st.toastWarn = warn; };
  const saveNow = () => { postHost({ cmd: 'save_settings', config: $state.snapshot(st.cfg), autostart: st.autostart }); setToast(`✓ ${tr(lang, 'toast_saved')} · ${new Date().toLocaleTimeString()}`); };
  const scheduleSave = (delayMs = 0) => { if (saveTimer) clearTimeout(saveTimer); if (delayMs <= 0) saveNow(); else saveTimer = setTimeout(saveNow, delayMs); };
  const runHotkeyAudit = () => { st.auditingHotkeys = true; postHost({ cmd: 'audit_hotkeys' }); };
  const probeHotkeyOwner = (spec: string) => { st.probingSpec = spec; st.probeResult = null; postHost({ cmd: 'probe_hotkey_owner', spec }); };
  const onToggleOverride = (v: boolean) => { st.cfg.override_conflict_hotkeys = v; scheduleSave(0); queueHkRefresh(true); };
  function onUpdateFilters(hidden: string[], custom: CustomFilterTab[], layout?: string) {
    st.cfg.hidden_builtin_filters = hidden; st.cfg.custom_filters = custom;
    if (layout) st.cfg.filter_bar_layout = layout;
    scheduleSave(0);
  }
  function onUpdateAvoidance(fullscreen: boolean, excluded: string[], localToggle?: string, taskbarRestore?: boolean) {
    st.cfg.suspend_hotkeys_in_fullscreen = fullscreen; st.cfg.hotkey_excluded_apps = excluded;
    if (localToggle !== undefined) st.cfg.hotkey_local_toggle = localToggle;
    if (taskbarRestore !== undefined) st.cfg.hotkey_yield_taskbar_restore = taskbarRestore;
    scheduleSave(0);
  }
  function onUpdateSuperPanel(patch: Partial<NonNullable<TomoyoConfig['super_panel']>>) {
    st.cfg.super_panel = patchSuperPanelConfig(st.cfg, patch); scheduleSave(0);
    if (patch.hotkey !== undefined || patch.enabled !== undefined) queueHkRefresh(activeTab === 'hotkeys');
  }
  const onUpdateCaptureTools = (nextTools: CaptureToolHotkeys, resetPluginBag = false) => { syncCaptureToolHotkeys(st.cfg, nextTools, resetPluginBag); scheduleSave(0); };
  function onUpdatePluginConfig(hotkeys: Record<string, string>, settings: Record<string, Record<string, string | number | boolean>>, displayModes?: Record<string, string>) {
    const hkChanged = st.cfg.plugin_hotkeys !== hotkeys;
    st.cfg.plugin_hotkeys = hotkeys; st.cfg.plugin_settings = settings;
    if (displayModes !== undefined) { st.cfg.plugin_display_modes = displayModes; scheduleSave(0); }
    else if (hkChanged) { scheduleSave(0); queueHkRefresh(activeTab === 'hotkeys'); }
    else scheduleSave(120);
  }
  function onResetPluginConfig(pluginId: string) {
    const r = resetPluginConfigFields(st.cfg, pluginId);
    onUpdatePluginConfig(r.hotkeys, r.settings, r.displayModes);
    setToast(lang === 'en' ? '✓ Plugin defaults restored' : '✓ 已恢复该插件默认设置');
  }
  const onSaveFlows = (next: WorkflowDef[]) => { st.flows = next; postHost({ cmd: 'save_flows', flows: $state.snapshot(next) }); };
  const onSaveSnippets = (next: SnippetEntry[]) => { st.snippets = next; postHost({ cmd: 'save_snippets', snippets: $state.snapshot(next) }); };
  const onSaveMcp = (next: McpServerEntry[]) => { st.mcpServers = next; postHost({ cmd: 'save_mcp_servers', servers: $state.snapshot(next) }); };
  const onProbeMcp = (srv: McpServerEntry) => { st.probingMcp = srv.name; st.mcpProbe = null; postHost({ cmd: 'probe_mcp_server', server: $state.snapshot(srv) }); };
  const onTogglePlugin = (id: string, enabled: boolean) => { st.cfg.disabled_plugins = computeDisabledPlugins(st.cfg.disabled_plugins, id, enabled); scheduleSave(0); queueHkRefresh(false); };
  function applyFreeKey(slot: CoreHotkeySlot, key: string) {
    const swapped = assignCoreHotkeyWithSwap(st.cfg, slot, key, { main: true, clipboard: false, translate: false, capture: false, pin: false, ocr: false, record: false });
    scheduleSave(0);
    if (swapped) setToast(lang === 'en' ? '✓ Updated & swapped duplicate key' : '✓ 已生效并自动互换重复键位');
    queueHkRefresh(true);
  }
  const requestSyncPreview = () => { st.syncLoading = true; postHost({ cmd: 'preview_sync' }); };
  const toggleSyncPreview = () => { st.syncOpen = !st.syncOpen; if (st.syncOpen) requestSyncPreview(); };
  const restoreSyncSnapshot = (id: string) => { st.restoringSnap = id; postHost({ cmd: 'restore_sync_snapshot', snapshot_id: id }); };

  function switchTab(id: SettingsTabId) {
    activeTab = id;
    if (id === 'hotkeys' && !st.hotkeyAudit && !st.auditingHotkeys) runHotkeyAudit();
    else if (id === 'plugins' && subPlugins === 'store' && !st.storeLoaded) { st.storeLoaded = true; fetchStore(); }
    else if (id === 'system' && subSystem === 'logs') refreshLogs();
    else if (id === 'system' && subSystem === 'updates' && !st.updatesCheckedOnce) {
      st.updatesCheckedOnce = true;
      if (!st.updateStatus || Math.floor(Date.now() / 1000) - (st.updateStatus.checked_at_unix || 0) > 300) checkUpdatesNow(false);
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
      const m = hit.pluginId ? st.plugins.find((p) => p.id.toLowerCase() === hit.pluginId!.toLowerCase()) : null;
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
    const plan = resolveInitialRoutePlan(route, st.plugins, lang);
    if (!plan) return;
    if (plan.subSearch) subSearch = plan.subSearch;
    if (plan.subFlows) subFlows = plan.subFlows;
    if (plan.subPlugins) subPlugins = plan.subPlugins;
    if (plan.subSystem) subSystem = plan.subSystem;
    if (plan.expandedPlugin !== undefined) expandedPlugin = plan.expandedPlugin;
    if (plan.searchCatalogQuery) { st.storeLoaded = true; fetchStore({ query: plan.searchCatalogQuery, category: 'all', runtime: 'all', sort: 'default', page: 1 }); }
    if (plan.warnToast) setToast(plan.warnToast, true);
    switchTab(plan.tab);
    if (plan.scrollTop) document.querySelector('.scroll')?.scrollTo?.(0, 0);
  }

  const regSources = () => (st.cfg.plugin_registries?.length ? st.cfg.plugin_registries : ['registry/index.json']);
  const fetchStore = (p?: StoreQueryParams) => {
    st.storeLoading = true;
    postHost({ cmd: 'fetch_store', sources: regSources(), query: p?.query || '', category: p?.category || 'all', runtime: p?.runtime || 'all', sort: p?.sort || 'default', page: p?.page || 1, page_size: 24, force_refresh: !!p?.force_refresh });
  };
  const inspectStoreDetail = (pluginId: string) => { st.storeDetailLoading = true; st.storeDetail = null; postHost({ cmd: 'fetch_plugin_detail', plugin_id: pluginId, sources: regSources() }); };
  function runStoreInstall(id: string, source: string, sha256: string) {
    const k = id || '__manual__'; st.installErrors = { ...st.installErrors, [k]: '' };
    if (!st.installingIds.includes(k)) st.installingIds = [...st.installingIds, k];
    postHost({ cmd: 'install_plugin', plugin_id: id, source, sha256 });
  }
  const checkPluginHealth = () => { st.checkingPluginHealth = true; postHost({ cmd: 'check_plugin_health', sources: regSources() }); };
  const refreshLogs = () => postHost({ cmd: 'read_logs', source: st.logSource, errors_only: st.logErrorsOnly });
  function checkUpdatesNow(manual = true) {
    if (checkTimer) { clearTimeout(checkTimer); checkTimer = null; }
    st.checkingUpdates = true; checkStartedAt = Date.now(); manualUpdateCheck = manual;
    postHost({ cmd: 'check_updates', repo: st.cfg.update.repo || OFFICIAL_REPO });
  }
  const installRelease = (rel: ReleaseInfo) => { st.installProgress = { percent: 4, message: lang === 'en' ? 'Downloading & verifying…' : '正在下载并校验安装包…' }; postHost({ cmd: 'install_update', release: rel }); };
  const onThemePick = (name: string) => { st.cfg.theme = name; applyThemeClass(name); postHost({ cmd: 'sync_theme', theme: name }); scheduleSave(0); };
  const onLanguageChange = (code: Lang) => { st.cfg.language = code; document.documentElement.lang = code === 'en' ? 'en' : 'zh-CN'; scheduleSave(0); };
  const onAutostartChange = (v: boolean) => { st.autostart = v; scheduleSave(0); };

  onMount(() => {
    installErrorTelemetry('settings_ui');
    applyThemeClass(st.cfg.theme);
    document.documentElement.lang = lang === 'en' ? 'en' : 'zh-CN';
    setToast(tr(lang, 'toast_ready'));
    postHost({ cmd: 'check_hotkey_health' });
    postHost({ cmd: 'check_plugin_updates', sources: regSources() });
    if (init.initial_route) applyInitialRoute(init.initial_route);
    const g = window as unknown as Record<string, unknown>;
    g.__TOMOYO_NAVIGATE_ROUTE__ = applyInitialRoute;
    requestAnimationFrame(() => postHost({ cmd: 'window_ready' }));

    const unsub = subscribeHost((data) => dispatchSettingsHostEvent(data, st, {
      init, setToast, scheduleSave, fetchStore,
      handleUpdateStatus: (nextSt: UpdateStatus | null) => {
        const finish = () => {
          st.checkingUpdates = false; st.updateStatus = nextSt; st.updatePulse = true;
          setTimeout(() => { st.updatePulse = false; }, 750);
          if (manualUpdateCheck && nextSt) {
            manualUpdateCheck = false;
            if (nextSt.state === 'up_to_date') setToast(lang === 'en' ? `✓ Up to date (v${nextSt.current || init.version})` : `✓ 当前已是最新版本 v${nextSt.current || init.version}`);
            else if (nextSt.state === 'available' && nextSt.release) setToast(lang === 'en' ? `↑ New release v${nextSt.release.version}` : `↑ 发现新版本 v${nextSt.release.version}`);
            else if (nextSt.state === 'error') setToast(`✗ ${nextSt.message || '检查更新失败'}`, true);
          }
          if (nextSt?.state === 'available' && nextSt.release?.download_url && st.cfg.update.auto_install && (!st.installProgress || st.installProgress.done)) installRelease(nextSt.release);
        };
        const remain = (manualUpdateCheck ? 480 : 0) - (Date.now() - checkStartedAt);
        if (remain > 0) checkTimer = setTimeout(finish, remain); else finish();
      },
    }));

    const onKey = (e: KeyboardEvent) => {
      if (!e.defaultPrevented && !isEditableKeyTarget(e.target) && ((e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey) || ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'f'))) {
        e.preventDefault(); searchInputEl?.focus(); searchInputEl?.select(); return;
      }
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      if (searchQuery.trim()) { e.preventDefault(); searchQuery = ''; searchIdx = 0; }
      else if (activeTab === 'plugins' && subPlugins === 'installed' && expandedPlugin) expandedPlugin = null;
      else postHost({ cmd: 'close' });
    };
    const onDown = (e: MouseEvent) => { if (searchQuery && !(e.target as HTMLElement | null)?.closest?.('[data-settings-search]')) { searchQuery = ''; searchIdx = 0; } };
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

{#snippet winBtn(lbl: string, cls: string, d: string, fn: () => void)}
  <button class="ctl-btn {cls}" aria-label={lbl} onclick={fn}><svg viewBox="0 0 12 12" width="11" height="11" fill="none"><path {d} stroke="currentColor" stroke-width="1.2" stroke-linecap="round"/></svg></button>
{/snippet}

<div class="window-frame">
  {#if init.frameless !== false}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <header class="titlebar" onmousedown={(e) => { if (e.button === 0 && !(e.target as HTMLElement | null)?.closest('button')) postHost({ cmd: 'start_window_drag' }); }} ondblclick={(e) => { if (!(e.target as HTMLElement | null)?.closest('button')) postHost({ cmd: 'toggle_maximize_window' }); }}>
      <div class="brand-area"><img class="mark" src={tomoyoLogo} alt="Tomoyo" width="16" height="16" draggable="false" /><span class="title">{lang === 'en' ? 'Tomoyo Settings Center' : 'Tomoyo 设置中心'}</span></div>
      <div class="win-controls">
        {@render winBtn('Minimize', '', 'M2 6h8', () => postHost({ cmd: 'minimize_window' }))}
        {@render winBtn('Maximize', '', 'M2.2 2.2h7.6v7.6H2.2z', () => postHost({ cmd: 'toggle_maximize_window' }))}
        {@render winBtn('Close', 'is-close', 'M2.5 2.5l7 7M9.5 2.5l-7 7', () => postHost({ cmd: 'close' }))}
      </div>
    </header>
  {/if}
  <div class="shell">
    <aside class="sidebar">
      <div class="brand"><img class="brand-logo" src={tomoyoLogo} alt="Tomoyo" width="32" height="32" draggable="false" /><div><div class="brand-name">Tomoyo</div><div class="brand-sub">{tr(lang, 'brand_sub')}</div></div></div>
      <nav class="nav">
        {#each NAV_ITEMS as item}
          <button data-tab={item.id} class="nav-item {activeTab === item.id ? 'is-active' : ''}" onclick={() => { if (item.id === 'plugins' && activeTab === 'plugins') expandedPlugin = null; switchTab(item.id); }}>
            <span class="nav-ico"><Icon name={item.icon} size={15} /></span><span>{tr(lang, item.key)}</span>
            {#if item.id === 'hotkeys' && conflictSlots.length > 0}<span class="nav-badge">{conflictSlots.length}</span>
            {:else if item.id === 'plugins' && pluginUpdateCount > 0}<span class="nav-badge upd-pill">{pluginUpdateCount}</span>{/if}
          </button>
        {/each}
      </nav>
      <div class="side-foot">{tr(lang, 'sidebar_foot')}</div>
    </aside>

    <main class="main">
      <div class="scroll">
        <div class="container">
          <div class="side-search" style="margin-bottom:14px" data-settings-search>
            <Input bind:inputEl={searchInputEl} bind:value={searchQuery} type="search" size="sm" placeholder={lang === 'en' ? 'Search settings, hotkeys, plugins… (/ or Ctrl+F)' : '搜索全部设置项、快捷键、插件…（按 / 或 Ctrl+F 直达）'} oninput={() => (searchIdx = 0)} onkeydown={onSearchKeyDown} />
            {#if searchQuery.trim()}
              <div class="hit-pop" role="listbox">
                {#if !searchHits.length}<div class="t-desc" style="padding:8px 10px">{lang === 'en' ? 'No matching settings' : '未找到匹配的设置项'}</div>
                {:else}{#each searchHits as hit, idx (hit.id)}
                  <button role="option" aria-selected={idx === searchIdx} data-search-hit={hit.id} class="hit-item {idx === searchIdx ? 'is-sel' : ''}" onmouseenter={() => (searchIdx = idx)} onclick={() => applySearchHit(hit)}>
                    <span>{lang === 'en' ? hit.en : hit.zh}</span><span class="t-pill">{formatSearchHitPath(hit, lang)}</span>
                  </button>
                {/each}{/if}
              </div>
            {/if}
          </div>

          {#if activeTab === 'core'}
            {@render subSeg(subCore, [{ value: 'general', label: tr(lang, 'nav_general') }, { value: 'appearance', label: tr(lang, 'nav_appearance') }], (v) => (subCore = v))}
            {#if subCore === 'general'}
              <GeneralTab {st} {lang} platform={init.platform} {onLanguageChange} {onAutostartChange} onToggleSyncPreview={toggleSyncPreview} onRefreshSyncPreview={requestSyncPreview} onRestoreSnapshot={restoreSyncSnapshot} onJumpDoctor={() => switchTab('hotkeys')} onSave={scheduleSave} />
            {:else}
              <AppearanceTab bind:cfg={st.cfg} {lang} systemFonts={st.systemFonts} onFontsUpdated={(list) => (st.systemFonts = list)} {onThemePick} onSave={scheduleSave} />
            {/if}
          {:else if activeTab === 'search'}
            {@render subSeg(subSearch, [{ value: 'indexing', label: lang === 'en' ? 'Apps & Filters' : '应用与标签' }, { value: 'web', label: tr(lang, 'nav_web') }], (v) => (subSearch = v))}
            {#if subSearch === 'indexing'}<SearchClipTab cfg={st.cfg} {lang} folderErr={st.folderErr} {onUpdateFilters} onSave={scheduleSave} />
            {:else}<WebSearchTab cfg={st.cfg} {lang} onSave={scheduleSave} />{/if}
          {:else if activeTab === 'hotkeys'}
            <HotkeysTab {st} {lang} platform={init.platform} runningApps={init.running_apps} onRunAudit={runHotkeyAudit} onProbe={probeHotkeyOwner} onApplyFreeKey={applyFreeKey} {onToggleOverride} {onUpdateAvoidance} {onUpdateSuperPanel} {onUpdatePluginConfig} {onSaveFlows} {onUpdateCaptureTools} onJumpFlows={() => { subFlows = 'flows'; switchTab('flows'); }} />
          {:else if activeTab === 'flows'}
            {@render subSeg(subFlows, [{ value: 'flows', label: lang === 'en' ? 'Action Flows' : '工作流管道' }, { value: 'snippets', label: lang === 'en' ? 'Snippets (snip)' : '短语模板库' }, { value: 'mcp', label: lang === 'en' ? 'MCP Tools' : 'MCP 服务' }], (v) => (subFlows = v))}
            <FlowsTab {st} {lang} sub={subFlows} flowsPath={init.flows_path || ''} snippetsPath={init.snippets_path || ''} mcpPath={init.mcp_path || ''} {onSaveFlows} {onSaveSnippets} {onSaveMcp} {onProbeMcp} />
          {:else if activeTab === 'plugins'}
            {#if !(subPlugins === 'installed' && expandedPlugin)}
              {@render subSeg(subPlugins, [{ value: 'installed', label: lang === 'en' ? 'Modules & Plugins' : '已安装与插件设置' }, { value: 'store', label: tr(lang, 'nav_store') }], (v) => { subPlugins = v; if (v === 'store' && !st.storeLoaded) { st.storeLoaded = true; fetchStore(); } })}
            {/if}
            {#if subPlugins === 'installed'}
              <PluginsTab {st} {lang} officialIcons={init.official_icons || {}} pluginsDir={init.plugins_dir} expandedId={expandedPlugin} onCheckHealth={checkPluginHealth} onToggleExpand={(id) => (expandedPlugin = id)} {onTogglePlugin} {onUpdatePluginConfig} {onResetPluginConfig} onJumpHotkeys={() => switchTab('hotkeys')} />
            {:else}
              <StoreTab {st} {lang} onQuery={fetchStore} onInspectDetail={inspectStoreDetail} onInstall={runStoreInstall} />
            {/if}
          {:else if activeTab === 'system'}
            {@render subSeg(subSystem, [{ value: 'updates', label: tr(lang, 'nav_updates') }, { value: 'logs', label: tr(lang, 'nav_logs') }], (v) => { subSystem = v; if (v === 'logs') refreshLogs(); })}
            {#if subSystem === 'updates'}
              <UpdatesTab {st} {lang} version={init.version} onCheckNow={() => checkUpdatesNow(true)} onInstall={installRelease} onSave={scheduleSave} />
            {:else}
              <LogsTab {st} {lang} onRefresh={refreshLogs} />
            {/if}
          {/if}
        </div>
      </div>

      <footer class="bottom-bar">
        {#if conflictSlots.length > 0}
          {@const c0 = conflictSlots[0]!}
          <button id="toast" class="conflict-bar-btn" onclick={() => switchTab('hotkeys')}>
            ⚠ {conflictSlots.length === 1
              ? (lang === 'en' ? `${c0.label} ${c0.st?.spec} conflict · Fix →` : `${c0.label}快捷键 ${c0.st?.spec} 冲突 · 点击定位 →`)
              : (lang === 'en' ? `${conflictSlots.length} conflicts (${c0.label} ${c0.st?.spec}) · Fix →` : `${conflictSlots.length} 项快捷键冲突（${c0.label} ${c0.st?.spec} 等）· 点击修复 →`)}
          </button>
        {:else}
          <span id="toast" class="toast {st.toastWarn ? 'is-warn' : ''}">{st.toastMsg}</span>
        {/if}
        <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'close' })}>{tr(lang, 'btn_close')}</button>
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
  :global(.side-search .hit-item), :global(.cap-cell), :global(.tpl-foot), :global(.sync-snap-row) { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  :global(.side-search .hit-item.is-sel) { background: var(--accent-soft); color: var(--accent); }
  :global(.cap-grid), :global(.tpl-grid) { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  :global(.cap-cell), :global(.sync-diff-row), :global(.sync-snap-row) { padding: 5px 9px; border-radius: 7px; border: 1px solid var(--border); background: var(--surface); }
  :global(.cap-inp) { width: 70px; height: 24px; text-align: center; border-radius: 5px; border: 1px solid var(--border-strong); background: var(--canvas); font: 600 11.5px var(--font-mono); outline: none; }
  :global(.sync-panel) { background: var(--canvas); gap: 8px; } :global(.sync-diffs), :global(.sync-snaps) { display: flex; flex-direction: column; gap: 6px; }
  :global(.sync-diff-row) { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; } :global(.tpl-foot) { margin-top: 3px; flex-wrap: wrap; }
  :global(.s-inp.is-inv) { border-color: var(--danger); }
</style>
