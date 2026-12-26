<script lang="ts">
  import { untrack } from 'svelte';
  import Icon from '../../lib/ui/Icon.svelte';
  import { localizePermission, localizeRuntime } from '../../lib/defaults';
  import { postHost } from '../../lib/ipc';
  import { tr, type Lang } from '../../lib/i18n';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import Input from '../../lib/ui/Input.svelte';
  import Select from '../../lib/ui/Select.svelte';

  export interface StoreItem {
    id: string; name: string; version: string; description: string;
    author?: string; license?: string; homepage?: string; runtime_kind: string;
    category?: string; display_mode?: string; icon_url?: string;
    keywords?: string[]; tags?: string[]; permissions?: string[];
    source: string; sha256: string; source_kind?: string; installable?: boolean;
    platform_compatible?: boolean; supported_platforms?: string[];
    min_tomoyo_version?: string; downloads?: number; updated_at?: string;
    installed?: boolean; removable?: boolean; installed_version?: string; update_available?: boolean;
  }
  export interface StoreQueryParams { query: string; category: string; runtime: string; sort: string; page: number; force_refresh?: boolean; }
  export interface StorePageMeta { total: number; catalogTotal: number; page: number; totalPages: number; categoryCounts: Record<string, number>; }

  let { st, lang, onQuery, onInspectDetail, onInstall }: {
    st: SettingsRuntimeState; lang: Lang;
    onQuery: (params: StoreQueryParams) => void;
    onInspectDetail: (pluginId: string) => void;
    onInstall: (id: string, source: string, sha256: string) => void;
  } = $props();

  let isEn = $derived(lang === 'en'), busyTxt = $derived(isEn ? 'Installing…' : '安装中…');
  const t = (zh: string, en: string) => (isEn ? en : zh);
  let catalogById = $state<Record<string, StoreItem>>({}), manualUrl = $state(''), manualSha = $state('');
  let query = $state(''), category = $state('all'), runtime = $state('all'), sort = $state('default'), uninstallArmedId = $state('');
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  let installedSet = $derived(new Set(st.plugins.map((p) => p.id.toLowerCase())));

  $effect(() => {
    if (!st.storeItems.length) return;
    const next: Record<string, StoreItem> = { ...untrack(() => catalogById) };
    for (const it of st.storeItems) next[it.id.toLowerCase()] = it;
    catalogById = next;
  });

  const P = 'dev.tomoyo.';
  const PACKS = [
    { id: 'pure-core', zh: '纯净微内核', en: 'Pure Core', dzh: '仅启动器与计算，0 插件常驻', den: 'Core launcher only (0 plugins)', ids: [] as string[] },
    { id: 'productivity', zh: '高频效率套件', en: 'Productivity', dzh: '剪贴板 + 截图录屏 + 翻译 + 分屏', den: 'Clipboard, Capture, Translate & Layout', ids: 'clipboard,capture,translate,winlayout'.split(',').map((s) => P + s) },
    { id: 'writing-ocr', zh: '写作识字套件', en: 'Writing & OCR', dzh: '离线 OCR + 备忘录 + Quiet.md', den: 'Offline OCR, Notes & Quiet.md', ids: 'ocr,notes,markdown-editor'.split(',').map((s) => P + s) },
    { id: 'full-suite', zh: '官方全家桶', en: 'Full Suite', dzh: '9 款官方插件一键配齐', den: 'All 9 official plugins', ids: 'clipboard,capture,translate,ocr,notes,markdown-editor,winlayout,devtools,regex'.split(',').map((s) => P + s) },
  ];
  const CATS = 'all:全部:All|productivity:效率:Productivity|docs:文档笔记:Docs|dev:开发调试:Dev|ai:AI 与识字:AI & OCR|media:图像媒体:Media|system:系统:System'
    .split('|').map((s) => { const [id, zh, en] = s.split(':'); return { id, zh, en }; });

  function packStats(ids: string[]) {
    let installedCount = 0, unsupported = 0;
    const missing: StoreItem[] = [];
    for (const id of ids) {
      const low = id.toLowerCase();
      if (installedSet.has(low) || catalogById[low]?.installed) { installedCount += 1; continue; }
      const item = catalogById[low];
      if (!item) continue;
      if (item.platform_compatible === false) unsupported += 1;
      else if (item.source && item.installable !== false) missing.push(item);
    }
    return { installedCount, missing, unsupported, total: ids.length };
  }

  function requestUninstall(id: string) {
    if (uninstallArmedId !== id) { uninstallArmedId = id; setTimeout(() => { if (uninstallArmedId === id) uninstallArmedId = ''; }, 3500); return; }
    uninstallArmedId = ''; postHost({ cmd: 'uninstall_plugin', plugin_id: id });
  }
  const emitQuery = (page = 1, force_refresh = false) => onQuery({ query, category, runtime, sort, page, force_refresh });
  const onSearchInput = () => { if (debounceTimer) clearTimeout(debounceTimer); debounceTimer = setTimeout(() => emitQuery(1), 160); };
  function seedHue(id: string): number { let h = 215; for (let i = 0; i < id.length; i++) h = (h * 33 + id.charCodeAt(i)) % 360; return h; }
  const modeText = (m?: string) => (m === 'inline' ? t('结果内嵌', 'Inline') : m === 'window' ? t('独立窗口', 'Window') : '');
  const isHighRisk = (perm: string) => ['shell_exec', 'filesystem_write', 'network'].includes(perm);
  const isBusy = (id: string) => st.installingIds.includes(id);
  const installOrUpgrade = (p: StoreItem) => onInstall(p.id, p.source, p.sha256);
  const submitManual = () => { const u = manualUrl.trim(); if (u) onInstall('', u, manualSha.trim()); };
  const statusPillText = (p: StoreItem) => (p.installed ? t('已安装', 'Installed') : p.platform_compatible === false ? t('暂不支持当前系统', 'Unsupported OS') : p.installable === false ? t('需手动导入', 'Manual Import') : '');
</script>

{#snippet storeLogo(p: StoreItem)}
  <div class="store-logo" style="background:{p.icon_url ? 'transparent' : `hsl(${seedHue(p.id)}, 62%, 48%)`}">
    {#if p.icon_url}<img src={p.icon_url} alt={p.id} width="36" height="36" />{:else}<span>{p.name.slice(0, 1).toUpperCase()}</span>{/if}
  </div>
{/snippet}

{#snippet errBox(errKey: string, retry: () => void)}
  {#if st.installErrors[errKey]}
    <div class="store-err-box" style="flex-basis:100%">
      <span>{st.installErrors[errKey]}</span>
      <div class="store-err-acts">
        <button class="cfg-pill" onclick={retry}>{t('重试', 'Retry')}</button>
        <button class="icon-x" aria-label="Dismiss" onclick={() => (st.installErrors = { ...st.installErrors, [errKey]: '' })}>✕</button>
      </div>
    </div>
  {/if}
{/snippet}

{#snippet installAct(p: StoreItem, fullUpd: boolean)}
  {@const pill = !fullUpd ? statusPillText(p) : (!p.installed ? statusPillText(p) : '')}
  {#if p.update_available}
    <button class="cfg-pill is-pri" disabled={isBusy(p.id)} onclick={() => installOrUpgrade(p)}><Icon name="Download" size={12} />{isBusy(p.id) ? busyTxt : fullUpd ? t(`升级至 v${p.version}`, `Upgrade v${p.version}`) : t('升级', 'Upgrade')}</button>
  {:else if !fullUpd && p.removable}
    <button class="cfg-pill is-del" onclick={() => requestUninstall(p.id)}><Icon name="Trash2" size={12} />{uninstallArmedId === p.id ? t('确认卸载?', 'Confirm?') : t('卸载', 'Uninstall')}</button>
  {:else if pill}
    <span class="t-pill">{pill}</span>
  {:else if !p.installed}
    <button class="cfg-pill is-pri" disabled={isBusy(p.id)} onclick={() => installOrUpgrade(p)}><Icon name="Download" size={12} />{isBusy(p.id) ? busyTxt : t('安装', 'Install')}</button>
  {/if}
{/snippet}

<div class="tab-head-bar">
  <div><h2>{tr(lang, 'h_store')}</h2><p class="tab-lead">{t(`按需安装官方与社区扩展（已收录 ${st.storeMeta.catalogTotal || st.storeItems.length} 款）`, `Browse & install extensions (${st.storeMeta.catalogTotal || st.storeItems.length} available)`)}</p></div>
  <div class="store-head-acts"><button class="cfg-pill" disabled={st.storeLoading} onclick={() => emitQuery(st.storeMeta.page, true)}><Icon name="RefreshCw" size={12} />{tr(lang, 'btn_refresh_store')}</button></div>
</div>

<div class="t-card packs-card" data-starter-packs>
  <div class="packs-head"><div><div class="t-label">{t('按需装机套件 (Starter Packs)', 'Starter Packs (On-Demand Setup)')}</div><div class="t-desc">{t('核心零捆绑；按需一键安装并可随时卸载。', 'Verified bundles, each individually removable.')}</div></div></div>
  <div class="packs-grid">
    {#each PACKS as pk}
      {@const ps = packStats(pk.ids)}
      {@const done = ps.total === 0 || ps.installedCount === ps.total}
      <div class="pack-item" data-pack={pk.id}>
        <div class="pack-top"><span class="pack-name">{isEn ? pk.en : pk.zh}</span><span class="t-pill {done ? 'is-ok' : ''}">{ps.total ? `${ps.installedCount}/${ps.total}` : t('0 插件', '0 plugins')}</span></div>
        <div class="pack-desc">{isEn ? pk.den : pk.dzh}</div>
        <div class="pack-foot">
          {#if done}
            <span class="pack-status"><Icon name="Check" size={12} />{ps.total === 0 ? (!st.plugins.length ? t('纯净微内核', 'Pure Core') : t('核心零捆绑', 'Zero Bloat')) : t('已全部配齐', 'All Installed')}</span>
          {:else if ps.missing.length}
            <button class="cfg-pill" onclick={() => ps.missing.forEach((it) => postHost({ cmd: 'install_plugin', plugin_id: it.id, source: it.source, sha256: it.sha256 }))}><Icon name="Download" size={12} />{t(`一键补装 (${ps.missing.length})`, `Install (${ps.missing.length})`)}</button>
          {:else}
            <span class="t-desc">{ps.unsupported > 0 ? t('系统不支持', 'OS unsupported') : t('刷新市场后补装', 'Refresh store')}</span>
          {/if}
        </div>
      </div>
    {/each}
  </div>
</div>

<div class="t-card store-toolbar">
  <div class="toolbar-row">
    <div style="flex:1;min-width:190px"><Input bind:value={query} size="sm" type="search" placeholder={t('检索市场插件（名称 / 关键词 / ID）…', 'Search plugins…')} oninput={onSearchInput} /></div>
    <Select size="sm" minWidth="126px" value={runtime} options={[{ value: 'all', label: t('全部运行时', 'All Runtimes') }, { value: 'stdio_jsonrpc', label: 'STDIO 原生' }, { value: 'wasm', label: 'WASM 沙箱' }, { value: 'webview', label: 'WebView2' }]} onchange={(v) => { runtime = v; emitQuery(1); }} />
    <Select size="sm" minWidth="112px" value={sort} options={[{ value: 'default', label: t('默认排序', 'Featured') }, { value: 'name', label: t('名称排序', 'Name A-Z') }, { value: 'downloads', label: t('热度下载', 'Popular') }]} onchange={(v) => { sort = v; emitQuery(1); }} />
  </div>
  <div class="cat-pills">
    {#each CATS as c}
      {@const cnt = c.id === 'all' ? st.storeMeta.catalogTotal : (st.storeMeta.categoryCounts[c.id] || 0)}
      {#if c.id === 'all' || cnt > 0}
        <button class="cat-pill {category === c.id ? 'is-active' : ''}" onclick={() => { category = c.id; emitQuery(1); }}>{isEn ? c.en : c.zh}{#if cnt > 0} <span class="cat-n">{cnt}</span>{/if}</button>
      {/if}
    {/each}
  </div>
</div>

{#if st.storeDetailLoading || st.storeDetail}
  {@const det = st.storeDetail}
  <div class="t-card detail-drawer">
    {#if st.storeDetailLoading && !det}<div class="t-skeleton" style="height:82px"></div>
    {:else if det}
      <div class="detail-head">
        {@render storeLogo(det)}
        <div style="flex:1;min-width:0">
          <div class="store-title"><span class="t-label">{det.name}</span><span class="t-pill">v{det.version}</span><span class="t-pill">{localizeRuntime(det.runtime_kind, isEn)}</span>{#if modeText(det.display_mode)}<span class="t-pill">{modeText(det.display_mode)}</span>{/if}</div>
          <div class="t-desc">{det.author || 'Community'} · {det.license || 'MIT'} · <span class="mono">{det.id}</span></div>
        </div>
        <button class="icon-x" aria-label="Close" onclick={() => (st.storeDetail = null)}><Icon name="X" size={14} /></button>
      </div>
      <p class="detail-desc">{det.description}</p>
      <div class="detail-grid"><div><span class="d-k">{t('触发词', 'Triggers')}</span> <span class="mono">{(det.keywords || []).join(', ') || '-'}</span></div><div><span class="d-k">SHA-256</span> <span class="mono">{det.sha256}</span></div></div>
      <div class="detail-perms">
        <span class="d-k">{t('声明权限', 'Permissions')}</span>
        {#if !(det.permissions || []).length}<span class="t-pill">{tr(lang, 'perm_none')}</span>
        {:else}{#each det.permissions || [] as perm}<span class="t-pill {isHighRisk(perm) ? 'perm-risk' : ''}">{#if isHighRisk(perm)}<Icon name="ShieldAlert" size={11} />{/if}{localizePermission(perm, isEn)}</span>{/each}{/if}
      </div>
      <div class="detail-foot">
        {#if det.homepage}<button class="cfg-pill" onclick={() => det.homepage && postHost({ cmd: 'open_external', url: det.homepage })}><Icon name="ExternalLink" size={12} />{t('项目主页', 'Homepage')}</button>{/if}
        <div style="flex:1"></div>{@render installAct(det, true)}
      </div>
    {/if}
  </div>
{/if}

<div class="t-card store-wrap">
  {#if st.storeStatus}<div class="t-desc" style="margin-bottom:10px">{st.storeStatus} · {t(`命中 ${st.storeMeta.total} 项`, `${st.storeMeta.total} matched`)}</div>{/if}
  {#if st.storeLoading}<div class="skel-list"><div class="t-skeleton" style="height:58px"></div><div class="t-skeleton" style="height:58px"></div></div>
  {:else if !st.storeItems.length}<div class="t-desc">{t('当前检索条件暂无匹配插件条目', 'No plugins match your filters.')}</div>
  {:else}{#each st.storeItems as p}
    {@const mLabel = modeText(p.display_mode)}
    <div class="store-row" style="flex-wrap:wrap">
      {@render storeLogo(p)}
      <div class="store-info">
        <div class="store-title">
          <span class="t-label">{p.name}</span><span class="t-pill">{localizeRuntime(p.runtime_kind, isEn)}</span>
          {#if mLabel}<span class="t-pill">{mLabel}</span>{/if}
          {#if p.id.startsWith('dev.tomoyo.example-')}<span class="t-pill">{t('示例', 'Sample')}</span>{/if}
          <span class="store-ver">v{p.version}</span>
          {#if p.update_available}<span class="t-pill upd-pill">↑ {p.installed_version} → {p.version}</span>{/if}
        </div>
        <div class="t-desc">{p.description}</div>
        <div class="store-meta"><span>{p.id}</span>{#if p.keywords?.length}<span>· {p.keywords.join(', ')}</span>{/if}</div>
      </div>
      <div class="store-act">
        <button class="cfg-pill" onclick={() => onInspectDetail(p.id)}><Icon name="Info" size={12} />{t('详情', 'Details')}</button>
        {@render installAct(p, false)}
      </div>
      {@render errBox(p.id, () => installOrUpgrade(p))}
    </div>
  {/each}{/if}

  {#if st.storeMeta.totalPages > 1}
    <div class="pager">
      <button class="cfg-pill" disabled={st.storeLoading || st.storeMeta.page <= 1} onclick={() => emitQuery(st.storeMeta.page - 1)}><Icon name="ChevronLeft" size={12} />{t('上一页', 'Prev')}</button>
      <span class="t-desc">{t(`第 ${st.storeMeta.page} / ${st.storeMeta.totalPages} 页 · 每页 24 项`, `Page ${st.storeMeta.page} / ${st.storeMeta.totalPages}`)}</span>
      <button class="cfg-pill" disabled={st.storeLoading || st.storeMeta.page >= st.storeMeta.totalPages} onclick={() => emitQuery(st.storeMeta.page + 1)}>{t('下一页', 'Next')}<Icon name="ChevronRight" size={12} /></button>
    </div>
  {/if}
</div>

<details class="t-card adv-details" style="margin-top:12px" open={!!st.installErrors['__manual__']} data-store-dev>
  <summary class="adv-sum"><span class="adv-sum-left">{t('高级 / 开发者选项', 'Advanced / Developer Options')}</span><span class="t-pill">{t('离线导入 / URL 安装', 'Offline .zip / URL')}</span></summary>
  <div class="adv-body">
    <div class="store-url-row">
      <button class="cfg-pill store-import-btn" onclick={() => postHost({ cmd: 'pick_plugin_package' })}><Icon name="Upload" size={12} />{t('导入本地 .zip 包', 'Import .zip')}</button>
      <div class="manual-url-in" style="flex:2;min-width:190px"><input class="s-inp" type="url" bind:value={manualUrl} placeholder="https://.../tomoyo-plugin.zip" /></div>
      <div class="manual-sha-in" style="flex:1;min-width:130px"><input class="s-inp" type="text" bind:value={manualSha} placeholder={t('SHA-256 校验值', 'SHA-256 hex')} /></div>
      <button class="cfg-pill is-pri store-url-submit" disabled={!manualUrl.trim() || isBusy('__manual__')} onclick={submitManual}>{isBusy('__manual__') ? busyTxt : t('下载安装', 'Download & Install')}</button>
    </div>
    {@render errBox('__manual__', submitManual)}
  </div>
</details>
