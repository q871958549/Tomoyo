<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import { tr, type Lang } from '../../lib/i18n';
  import type { CustomFilterTab, TomoyoConfig } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import Slider from '../../lib/ui/Slider.svelte';
  import Switch from '../../lib/ui/Switch.svelte';
  import FilterTabsCard from './FilterTabsCard.svelte';

  interface Props {
    cfg: TomoyoConfig;
    lang: Lang;
    folderErr: string;
    onUpdateFilters: (hidden: string[], custom: CustomFilterTab[], layout?: string) => void;
    onSave: (delayMs?: number) => void;
  }

  let { cfg, lang, folderErr, onUpdateFilters, onSave }: Props = $props();

  const evPresets = [
    { tok: '!*.tmp', zh: '临时文件', en: 'Temp files' },
    { tok: '!node_modules', zh: 'node_modules', en: 'node_modules' },
    { tok: '!.git', zh: '.git 目录', en: '.git folder' },
    { tok: '!*.log', zh: '日志文件', en: 'Log files' },
    { tok: '!target', zh: 'Rust 编译缓存', en: 'Rust target' },
    { tok: '!dist', zh: '构建产物 dist', en: 'Build dist' },
    { tok: '!*.bak', zh: '备份文件', en: 'Backup files' },
  ];

  let activeEvTokens = $derived(
    new Set((cfg.everything.extra_filter || '').split(/\s+/).filter(Boolean))
  );

  function toggleEvToken(tok: string) {
    const next = new Set(activeEvTokens);
    if (next.has(tok)) next.delete(tok);
    else next.add(tok);
    cfg.everything.extra_filter = [...next].join(' ');
    onSave(0);
  }

  function removeDir(idx: number) {
    cfg.apps.extra_dirs = cfg.apps.extra_dirs.filter((_, i) => i !== idx);
    onSave(0);
  }
</script>

<div class="tab-head">
  <h2>{tr(lang, 'h_search')}</h2>
  <p class="tab-lead">{tr(lang, 'lead_search')}</p>
</div>

<!-- Apps Indexing -->
<div class="t-card">
  <div class="t-row">
    <div>
      <div class="t-label">{tr(lang, 'lbl_apps_org')}</div>
      <div class="t-desc">{tr(lang, 'desc_apps_org')}</div>
    </div>
    <Switch checked={cfg.apps.auto_detect_desktop_organizers} onchange={(v) => { cfg.apps.auto_detect_desktop_organizers = v; onSave(0); }} />
  </div>

  <div class="t-row">
    <div>
      <div class="t-label">{tr(lang, 'lbl_apps_depth')}</div>
      <div class="t-desc">{tr(lang, 'desc_apps_depth')}</div>
    </div>
    <Slider
      value={cfg.apps.extra_scan_depth}
      min={1}
      max={12}
      step={1}
      format={(v) => (lang === 'en' ? `${v} lvl${v > 1 ? 's' : ''}` : `${v} 层`)}
      oninput={(v) => { cfg.apps.extra_scan_depth = v; onSave(160); }}
    />
  </div>

  <div class="t-row col-row">
    <div class="col-head">
      <div>
        <div class="t-label">{tr(lang, 'lbl_apps_dirs')}</div>
        <div class="t-desc">{tr(lang, 'desc_apps_dirs')}</div>
      </div>
      <Button variant="secondary" onclick={() => postHost({ cmd: 'pick_folder' })}>
        <Icon name="FolderPlus" size={14} />
        {tr(lang, 'btn_browse_dir')}
      </Button>
    </div>

    {#if cfg.apps.extra_dirs.length === 0}
      <div class="empty-box">{tr(lang, 'dirs_empty')}</div>
    {:else}
      <div class="dir-list">
        {#each cfg.apps.extra_dirs as dir, idx}
          <div class="dir-item">
            <Icon name="FolderOpen" size={14} class="dir-ico" />
            <span class="dir-txt" title={dir}>{dir}</span>
            <Button variant="danger" size="sm" onclick={() => removeDir(idx)}>
              <Icon name="Trash2" size={13} />
              {tr(lang, 'del')}
            </Button>
          </div>
        {/each}
      </div>
    {/if}
    {#if folderErr}
      <div class="err-msg">{folderErr}</div>
    {/if}
  </div>
</div>

<!-- Everything -->
<div class="t-card" style="margin-top:14px">
  {#each [
    ['lbl_ev_global', 'desc_ev_global', cfg.everything.max_global_results, 0, 10, 1, (v: number) => (v === 0 ? (lang === 'en' ? 'Off' : '关闭') : lang === 'en' ? `${v}` : `${v} 条`), (v: number) => { cfg.everything.max_global_results = v; onSave(160); }],
    ['lbl_ev_ded', 'desc_ev_ded', cfg.everything.max_dedicated_results, 10, 50, 5, (v: number) => (lang === 'en' ? `${v}` : `${v} 条`), (v: number) => { cfg.everything.max_dedicated_results = v; onSave(160); }],
  ] as [lk, dk, val, mn, mx, stp, fmt, fn]}
    <div class="t-row">
      <div><div class="t-label">{tr(lang, lk as string)}</div><div class="t-desc">{tr(lang, dk as string)}</div></div>
      <Slider value={val as number} min={mn as number} max={mx as number} step={stp as number} format={fmt as (v: number) => string} oninput={fn as (v: number) => void} />
    </div>
  {/each}

  <div class="t-row col-row">
    <div>
      <div class="t-label">{tr(lang, 'lbl_ev_filter')}</div>
      <div class="t-desc">{tr(lang, 'desc_ev_filter')}</div>
    </div>
    <div class="chip-grid">
      {#each evPresets as p}
        <button
          type="button"
          class="t-chip {activeEvTokens.has(p.tok) ? 'is-on' : ''}"
          onclick={() => toggleEvToken(p.tok)}
        >
          {activeEvTokens.has(p.tok) ? '✓ ' : '+ '}{lang === 'en' ? p.en : p.zh}
        </button>
      {/each}
    </div>
    <details class="adv-sub" data-ev-advanced>
      <summary class="adv-sum">
        <span class="adv-sum-left">{lang === 'en' ? 'Advanced Custom Filter Syntax' : '高级自定义过滤语法'}</span>
        {#if cfg.everything.extra_filter.trim()}
          <span class="t-pill">{lang === 'en' ? 'Active' : '已启用'}</span>
        {/if}
      </summary>
      <div class="adv-body">
        <Input
          size="sm"
          mono
          value={cfg.everything.extra_filter}
          placeholder={lang === 'en' ? 'e.g. !*.tmp !node_modules (space-separated)' : '例如 !*.tmp !node_modules（空格分隔排除规则）'}
          oninput={(v) => { cfg.everything.extra_filter = v; onSave(180); }}
        />
        <div class="t-desc" style="margin-top:6px">
          {cfg.everything.extra_filter.trim()
            ? (lang === 'en' ? 'Prefix with ! to exclude matching files or folders.' : '以 ! 开头表示排除匹配的文件或文件夹，多条规则以空格分隔。')
            : tr(lang, 'ev_filter_none')}
        </div>
      </div>
    </details>
  </div>
</div>

<!-- User-Extensible Search Filter Tabs -->
<FilterTabsCard {cfg} {lang} {onUpdateFilters} />

