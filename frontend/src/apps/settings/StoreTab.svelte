<script lang="ts">
  import { untrack } from 'svelte';
  import Icon from '../../lib/ui/Icon.svelte';
  import { localizePermission, localizeRuntime } from '../../lib/defaults';
  import { postHost } from '../../lib/ipc';
  import { tr, type Lang } from '../../lib/i18n';
  import Input from '../../lib/ui/Input.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import StarterPacksCard from './StarterPacksCard.svelte';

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

  interface Props {
    lang: Lang; items: StoreItem[]; installedIds?: string[]; meta: StorePageMeta;
    statusText: string; loading: boolean; detail?: StoreItem | null; detailLoading?: boolean;
    installingIds?: string[]; installErrors?: Record<string, string>;
    onQuery: (params: StoreQueryParams) => void;
    onInspectDetail?: (pluginId: string) => void;
    onCloseDetail?: () => void;
    onInstall?: (p: StoreItem) => void;
    onInstallManual?: (url: string, sha: string) => void;
    onPickLocalZip?: () => void;
    onDismissError?: (id: string) => void;
  }

  let { lang, items, installedIds = [], meta, statusText, loading, detail = null, detailLoading = false, installingIds = [], installErrors = {}, onQuery, onInspectDetail, onCloseDetail, onInstall, onInstallManual, onPickLocalZip, onDismissError }: Props = $props();
  let isEn = $derived(lang === 'en'), busyTxt = $derived(lang === 'en' ? 'Installing…' : '安装中…');
  let catalogById = $state<Record<string, StoreItem>>({});
  let showUrlInstall = $state(false), manualUrl = $state(''), manualSha = $state('');

  $effect(() => {
    if (items.length === 0) return;
    const next: Record<string, StoreItem> = { ...untrack(() => catalogById) };
    for (const it of items) next[it.id.toLowerCase()] = it;
    catalogById = next;
  });

  let query = $state(''), category = $state('all'), runtime = $state('all'), sort = $state('default');
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;
  const CATS = [
    ['all', '全部', 'All'], ['productivity', '效率', 'Productivity'], ['docs', '文档笔记', 'Docs'],
    ['dev', '开发调试', 'Dev'], ['ai', 'AI 与识字', 'AI & OCR'], ['media', '图像媒体', 'Media'], ['system', '系统', 'System'],
  ] as const;

  let uninstallArmedId = $state('');

  function requestUninstall(id: string) {
    if (uninstallArmedId !== id) {
      uninstallArmedId = id;
      setTimeout(() => { if (uninstallArmedId === id) uninstallArmedId = ''; }, 3500);
      return;
    }
    uninstallArmedId = '';
    postHost({ cmd: 'uninstall_plugin', plugin_id: id });
  }

  function emitQuery(page = 1, force_refresh = false) { onQuery({ query, category, runtime, sort, page, force_refresh }); }
  function onSearchInput() { if (debounceTimer) clearTimeout(debounceTimer); debounceTimer = setTimeout(() => emitQuery(1), 160); }
  function seedHue(id: string): number { let h = 215; for (let i = 0; i < id.length; i++) h = (h * 33 + id.charCodeAt(i)) % 360; return h; }
  function modeText(mode?: string): string { return mode === 'inline' ? (isEn ? 'Inline' : '结果内嵌') : mode === 'window' ? (isEn ? 'Window' : '独立窗口') : ''; }
  function isHighRisk(perm: string): boolean { return ['shell_exec', 'filesystem_write', 'network'].includes(perm); }
  function isBusy(id: string): boolean { return installingIds.includes(id); }
  function installOrUpgrade(p: StoreItem) { if (onInstall) onInstall(p); else postHost({ cmd: 'install_plugin', plugin_id: p.id, source: p.source, sha256: p.sha256 }); }
  function submitManual() {
    const u = manualUrl.trim();
    if (!u) return;
    if (onInstallManual) onInstallManual(u, manualSha.trim());
    else postHost({ cmd: 'install_plugin', plugin_id: '', source: u, sha256: manualSha.trim() });
  }
</script>

{#snippet errBox(errKey: string, retry: () => void)}
  {#if installErrors[errKey]}
    <div class="store-err-box" style="flex-basis:100%">
      <span>{installErrors[errKey]}</span>
      <div class="store-err-acts">
        <button type="button" class="cfg-pill" onclick={retry}>{isEn ? 'Retry' : '重试'}</button>
        <button type="button" class="icon-x" aria-label="Dismiss" onclick={() => onDismissError?.(errKey)}>✕</button>
      </div>
    </div>
  {/if}
{/snippet}

{#snippet installAct(p: StoreItem, fullUpd: boolean)}
  {#if p.update_available}
    <button type="button" class="cfg-pill is-pri" disabled={isBusy(p.id)} onclick={() => installOrUpgrade(p)}>
      <Icon name="Download" size={12} />{isBusy(p.id) ? busyTxt : fullUpd ? (isEn ? `Upgrade v${p.version}` : `升级至 v${p.version}`) : (isEn ? 'Upgrade' : '升级')}
    </button>
  {:else if !fullUpd && p.removable}
    <button type="button" class="cfg-pill is-del" onclick={() => requestUninstall(p.id)}>
      <Icon name="Trash2" size={12} />{uninstallArmedId === p.id ? (isEn ? 'Confirm?' : '确认卸载?') : (isEn ? 'Uninstall' : '卸载')}
    </button>
  {:else if !fullUpd && p.installed}
    <span class="t-pill">{isEn ? 'Installed' : '已安装'}</span>
  {:else if !p.installed && p.platform_compatible === false}
    <span class="t-pill">{isEn ? 'Unsupported OS' : '暂不支持当前系统'}</span>
  {:else if !p.installed && p.installable === false}
    <span class="t-pill">{isEn ? 'Manual Import' : '需手动导入'}</span>
  {:else if !p.installed}
    <button type="button" class="cfg-pill is-pri" disabled={isBusy(p.id)} onclick={() => installOrUpgrade(p)}>
      <Icon name="Download" size={12} />{isBusy(p.id) ? busyTxt : (isEn ? 'Install' : '安装')}
    </button>
  {/if}
{/snippet}

<div class="tab-head-bar">
  <div>
    <h2>{tr(lang, 'h_store')}</h2>
    <p class="tab-lead">{isEn ? `Sharded catalog (${meta.catalogTotal || items.length} indexed)` : `分片索引 + 离线/远程直装（已索引 ${meta.catalogTotal || items.length} 款）`}</p>
  </div>
  <div class="store-head-acts">
    <button type="button" class="cfg-pill store-import-btn" onclick={() => (onPickLocalZip ? onPickLocalZip() : postHost({ cmd: 'pick_plugin_package' }))}>
      <Icon name="Upload" size={12} />{isEn ? 'Import .zip' : '导入 .zip'}
    </button>
    <button type="button" class="cfg-pill store-url-btn" class:is-open={showUrlInstall} onclick={() => (showUrlInstall = !showUrlInstall)}>
      <Icon name="Download" size={12} />{isEn ? 'From URL' : 'URL 安装'}
    </button>
    <button type="button" class="cfg-pill" disabled={loading} onclick={() => emitQuery(meta.page, true)}>
      <Icon name="RefreshCw" size={12} />{tr(lang, 'btn_refresh_store')}
    </button>
  </div>
</div>

{#if showUrlInstall}
  <div class="t-card store-url-bar">
    <div class="store-url-row">
      <div class="manual-url-in" style="flex:2;min-width:200px"><input class="s-inp" type="url" bind:value={manualUrl} placeholder="https://.../tomoyo-plugin.zip" /></div>
      <div class="manual-sha-in" style="flex:1;min-width:140px"><input class="s-inp" type="text" bind:value={manualSha} placeholder={isEn ? 'Required SHA-256 hex' : '必填 SHA-256 摘要'} /></div>
      <button type="button" class="cfg-pill is-pri store-url-submit" disabled={!manualUrl.trim() || isBusy('__manual__')} onclick={submitManual}>
        {isBusy('__manual__') ? busyTxt : (isEn ? 'Download & Install' : '下载安装')}
      </button>
    </div>
    {@render errBox('__manual__', submitManual)}
  </div>
{/if}

<StarterPacksCard {lang} {catalogById} {installedIds} />

<div class="t-card store-toolbar">
  <div class="toolbar-row">
    <div style="flex:1;min-width:190px">
      <Input bind:value={query} size="sm" type="search" placeholder={isEn ? 'Search 10k+ plugins…' : '检索市场插件（名称 / 关键词 / 作者 / ID）…'} oninput={onSearchInput} />
    </div>
    <Select size="sm" minWidth="126px" value={runtime} options={[{ value: 'all', label: isEn ? 'All Runtimes' : '全部运行时' }, { value: 'stdio_jsonrpc', label: 'STDIO 原生' }, { value: 'wasm', label: 'WASM 沙箱' }, { value: 'webview', label: 'WebView2' }]} onchange={(v) => { runtime = v; emitQuery(1); }} />
    <Select size="sm" minWidth="112px" value={sort} options={[{ value: 'default', label: isEn ? 'Featured' : '默认排序' }, { value: 'name', label: isEn ? 'Name A-Z' : '名称排序' }, { value: 'downloads', label: isEn ? 'Popular' : '热度下载' }]} onchange={(v) => { sort = v; emitQuery(1); }} />
  </div>
  <div class="cat-pills">
    {#each CATS as [cid, czh, cen]}
      {@const cnt = cid === 'all' ? meta.catalogTotal : (meta.categoryCounts[cid] || 0)}
      {#if cid === 'all' || cnt > 0}
        <button type="button" class="cat-pill {category === cid ? 'is-active' : ''}" onclick={() => { category = cid; emitQuery(1); }}>
          {isEn ? cen : czh}{#if cnt > 0} <span class="cat-n">{cnt}</span>{/if}
        </button>
      {/if}
    {/each}
  </div>
</div>

{#if detailLoading || detail}
  <div class="t-card detail-drawer">
    {#if detailLoading && !detail}
      <div class="t-skeleton" style="height:82px"></div>
    {:else if detail}
      <div class="detail-head">
        <div class="store-logo" style="background:{detail.icon_url ? 'transparent' : `hsl(${seedHue(detail.id)}, 62%, 48%)`}">
          {#if detail.icon_url}<img src={detail.icon_url} alt={detail.id} width="36" height="36" />{:else}<span>{detail.name.slice(0, 1).toUpperCase()}</span>{/if}
        </div>
        <div style="flex:1;min-width:0">
          <div class="store-title">
            <span class="t-label">{detail.name}</span>
            <span class="t-pill">v{detail.version}</span>
            <span class="t-pill">{localizeRuntime(detail.runtime_kind, isEn)}</span>
            {#if modeText(detail.display_mode)}<span class="t-pill">{modeText(detail.display_mode)}</span>{/if}
          </div>
          <div class="t-desc">{detail.author || 'Community'} · {detail.license || 'MIT'} · <span class="mono">{detail.id}</span></div>
        </div>
        <button type="button" class="icon-x" aria-label="Close" onclick={() => onCloseDetail?.()}><Icon name="X" size={14} /></button>
      </div>
      <p class="detail-desc">{detail.description}</p>
      <div class="detail-grid">
        <div><span class="d-k">{isEn ? 'Triggers' : '触发词'}</span> <span class="mono">{(detail.keywords || []).join(', ') || '-'}</span></div>
        <div><span class="d-k">SHA-256</span> <span class="mono">{detail.sha256}</span></div>
      </div>
      <div class="detail-perms">
        <span class="d-k">{isEn ? 'Permissions' : '声明权限'}</span>
        {#if (detail.permissions || []).length === 0}
          <span class="t-pill">{tr(lang, 'perm_none')}</span>
        {:else}
          {#each detail.permissions || [] as perm}
            <span class="t-pill {isHighRisk(perm) ? 'perm-risk' : ''}">{#if isHighRisk(perm)}<Icon name="ShieldAlert" size={11} />{/if}{localizePermission(perm, isEn)}</span>
          {/each}
        {/if}
      </div>
      <div class="detail-foot">
        {#if detail.homepage}
          <button type="button" class="cfg-pill" onclick={() => detail?.homepage && postHost({ cmd: 'open_external', url: detail.homepage })}>
            <Icon name="ExternalLink" size={12} />{isEn ? 'Homepage' : '项目主页'}
          </button>
        {/if}
        <div style="flex:1"></div>
        {@render installAct(detail, true)}
      </div>
    {/if}
  </div>
{/if}

<div class="t-card store-wrap">
  {#if statusText}<div class="t-desc" style="margin-bottom:10px">{statusText} · {isEn ? `${meta.total} matched` : `命中 ${meta.total} 项`}</div>{/if}
  {#if loading}
    <div class="skel-list"><div class="t-skeleton" style="height:58px"></div><div class="t-skeleton" style="height:58px"></div></div>
  {:else if items.length === 0}
    <div class="t-desc">{isEn ? 'No plugins match your filters.' : '当前检索条件暂无匹配插件条目'}</div>
  {:else}
    {#each items as p}
      {@const mLabel = modeText(p.display_mode)}
      <div class="store-row" style="flex-wrap:wrap">
        <div class="store-logo" style="background:{p.icon_url ? 'transparent' : `hsl(${seedHue(p.id)}, 62%, 48%)`}">
          {#if p.icon_url}<img src={p.icon_url} alt={p.id} width="36" height="36" />{:else}<span>{p.name.slice(0, 1).toUpperCase()}</span>{/if}
        </div>
        <div class="store-info">
          <div class="store-title">
            <span class="t-label">{p.name}</span>
            <span class="t-pill">{localizeRuntime(p.runtime_kind, isEn)}</span>
            {#if mLabel}<span class="t-pill">{mLabel}</span>{/if}
            {#if p.id.startsWith('dev.tomoyo.example-')}<span class="t-pill">{isEn ? 'Sample' : '示例'}</span>{/if}
            <span class="store-ver">v{p.version}</span>
            {#if p.update_available}<span class="t-pill upd-pill">↑ {p.installed_version} → {p.version}</span>{/if}
          </div>
          <div class="t-desc">{p.description}</div>
          <div class="store-meta"><span>{p.id}</span>{#if p.keywords?.length}<span>· {(p.keywords || []).join(', ')}</span>{/if}{#if p.sha256}<span>· SHA-256 {(p.sha256 || '').slice(0, 12)}…</span>{/if}</div>
        </div>
        <div class="store-act">
          <button type="button" class="cfg-pill" onclick={() => onInspectDetail?.(p.id)}><Icon name="Info" size={12} />{isEn ? 'Details' : '详情'}</button>
          {@render installAct(p, false)}
        </div>
        {@render errBox(p.id, () => installOrUpgrade(p))}
      </div>
    {/each}
  {/if}

  {#if meta.totalPages > 1}
    <div class="pager">
      <button type="button" class="cfg-pill" disabled={loading || meta.page <= 1} onclick={() => emitQuery(meta.page - 1)}>
        <Icon name="ChevronLeft" size={12} />{isEn ? 'Prev' : '上一页'}
      </button>
      <span class="t-desc">{isEn ? `Page ${meta.page} / ${meta.totalPages}` : `第 ${meta.page} / ${meta.totalPages} 页 · 每页 24 项`}</span>
      <button type="button" class="cfg-pill" disabled={loading || meta.page >= meta.totalPages} onclick={() => emitQuery(meta.page + 1)}>
        {isEn ? 'Next' : '下一页'}<Icon name="ChevronRight" size={12} />
      </button>
    </div>
  {/if}
</div>
