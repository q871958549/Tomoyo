<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import type { Lang } from '../../lib/i18n';
  import type { StoreItem } from './StoreTab.svelte';

  type PackRow = [string, string, string, string, string, string[]];
  const P = 'dev.tomoyo.';
  const PACKS: PackRow[] = [
    ['pure-core', '纯净微内核', 'Pure Microkernel', '仅启动器、文件与计算，0 插件常驻', 'Core launcher only (0 plugins)', []],
    ['productivity', '高频效率套件', 'Productivity Pack', '剪贴板 + 截图录屏 + 翻译 + 分屏', 'Clipboard, Capture, Translate & WinLayout', [`${P}clipboard`, `${P}capture`, `${P}translate`, `${P}winlayout`]],
    ['writing-ocr', '写作识字套件', 'Writing & OCR Pack', '离线 OCR + 备忘录 + Quiet.md', 'Offline OCR, Notes & Quiet.md', [`${P}ocr`, `${P}notes`, `${P}markdown-editor`]],
    ['full-suite', '官方全家桶', 'Full Official Suite', '9 款官方 STDIO/WASM 插件一键配齐', 'All 9 official STDIO & WASM plugins', [`${P}clipboard`, `${P}capture`, `${P}translate`, `${P}ocr`, `${P}notes`, `${P}markdown-editor`, `${P}winlayout`, `${P}devtools`, `${P}regex`]],
  ];

  let { lang, catalogById, installedIds }: { lang: Lang; catalogById: Record<string, StoreItem>; installedIds: string[] } = $props();
  let isEn = $derived(lang === 'en');
  let installedSet = $derived(new Set(installedIds.map((x) => x.toLowerCase())));

  function isInstalled(id: string): boolean {
    const low = id.toLowerCase();
    return installedSet.has(low) || !!catalogById[low]?.installed;
  }

  function packStats(ids: string[]) {
    let installedCount = 0, unsupported = 0;
    const missing: StoreItem[] = [];
    for (const id of ids) {
      if (isInstalled(id)) { installedCount += 1; continue; }
      const item = catalogById[id.toLowerCase()];
      if (!item) continue;
      if (item.platform_compatible === false) unsupported += 1;
      else if (item.source && item.installable !== false) missing.push(item);
    }
    return { installedCount, missing, unsupported, total: ids.length };
  }
</script>

<div class="t-card packs-card" data-starter-packs>
  <div class="packs-head">
    <div>
      <div class="t-label">{isEn ? 'Starter Packs (On-Demand Setup)' : '按需装机套件 (Starter Packs)'}</div>
      <div class="t-desc">{isEn ? 'SHA-256 verified bundles, each individually removable.' : '核心保持纯净；按需一键 SHA-256 验签安装并可随时卸载。'}</div>
    </div>
  </div>
  <div class="packs-grid">
    {#each PACKS as [pid, zh, en, dzh, den, ids]}
      {@const st = packStats(ids)}
      <div class="pack-item" data-pack={pid}>
        <div class="pack-top">
          <span class="pack-name">{isEn ? en : zh}</span>
          <span class="t-pill {st.total === 0 || st.installedCount === st.total ? 'is-ok' : ''}">{st.total ? `${st.installedCount}/${st.total}` : isEn ? '0 plugins' : '0 插件'}</span>
        </div>
        <div class="pack-desc">{isEn ? den : dzh}</div>
        <div class="pack-foot">
          {#if st.total === 0}
            <span class="pack-status"><Icon name="Check" size={12} />{installedIds.length === 0 ? (isEn ? 'Pure Core Active' : '纯净微内核') : (isEn ? 'Zero Core Bloat' : '核心零捆绑')}</span>
          {:else if st.installedCount === st.total}
            <span class="pack-status"><Icon name="Check" size={12} />{isEn ? 'All Installed' : '已全部配齐'}</span>
          {:else if st.missing.length > 0}
            <button type="button" class="cfg-pill" onclick={() => st.missing.forEach((it) => postHost({ cmd: 'install_plugin', plugin_id: it.id, source: it.source, sha256: it.sha256 }))}>
              <Icon name="Download" size={12} />{isEn ? `Install (${st.missing.length})` : `一键补装 (${st.missing.length})`}
            </button>
          {:else}
            <span class="t-desc">{st.unsupported > 0 ? (isEn ? 'OS unsupported' : '系统不支持') : (isEn ? 'Refresh store' : '刷新市场后补装')}</span>
          {/if}
        </div>
      </div>
    {/each}
  </div>
</div>
