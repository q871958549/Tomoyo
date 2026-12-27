<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import { tr, type Lang } from '../../lib/i18n';
  import type { CustomFilterTab, SelectOption, TomoyoConfig } from '../../lib/types';
  import Input from '../../lib/ui/Input.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import Switch from '../../lib/ui/Switch.svelte';
  import SettingRow from './SettingRow.svelte';

  let { cfg, lang, folderErr, onUpdateFilters, onSave }: {
    cfg: TomoyoConfig; lang: Lang; folderErr: string;
    onUpdateFilters: (hidden: string[], custom: CustomFilterTab[], layout?: string) => void;
    onSave: (delayMs?: number) => void;
  } = $props();
  const t = (zh: string, en: string) => (lang === 'en' ? en : zh);

  const evPresets = '!*.tmp:临时文件:Temp|!node_modules:node_modules:node_modules|!.git:.git:.git|!*.log:日志:Logs|!target:Rust target:target|!dist:dist:dist|!*.bak:备份:Backups'
    .split('|').map((s) => { const [tok, zh, en] = s.split(':'); return { tok, zh, en }; });
  let activeEvTokens = $derived(new Set((cfg.everything.extra_filter || '').split(/\s+/).filter(Boolean)));

  function toggleEvToken(tok: string) {
    const next = new Set(activeEvTokens);
    if (next.has(tok)) next.delete(tok); else next.add(tok);
    cfg.everything.extra_filter = [...next].join(' ');
    onSave(0);
  }

  const MAX_CUSTOM = 32;
  const BUILTINS = 'app:应用:Apps|plugin:插件:Plugins|folder:文件夹:Folders|pdf:PDF:PDF|excel:Excel:Excel|word:Word:Word|ppt:PPT:PPT|image:图片:Images|archive:压缩:Zip'
    .split('|').map((s) => { const [id, zh, en] = s.split(':'); return { id, zh, en }; });
  const PRESETS = `code|代码|Code|@code|rs;ts;tsx;js;py;go;c;cpp;h;toml|
video|视频|Video|@video|mp4;mkv;mov;avi;webm;flv|
audio|音频|Audio|@audio|mp3;flac;wav;aac;m4a;ogg|
markdown|Markdown|Markdown|@md|md;markdown;txt|
installer|安装包|Installer|@setup|exe;msi;msix;dmg;AppImage;deb|
design|设计稿|Design|@design|psd;fig;sketch;ai;xd;blend|
ebook|电子书|eBook|@book|epub;mobi;azw3;djvu|
config|配置|Config|@cfg|json;yaml;yml;toml;ini;env|
today|今日|Today|@today||dm:today`.split('\n').map((r) => r.split('|'));
  const RULE_TPLS = [['fig;psd;sketch', '后缀;', 'Ext'], ['folder:', '仅目录', 'Folders'], ['size:>50mb', '50MB+', '50MB+'], ['dm:today', '今日', 'Today']];

  let customTabs = $derived(cfg.custom_filters || []);
  let hiddenSet = $derived(new Set((cfg.hidden_builtin_filters || []).map((s) => s.toLowerCase())));
  let layoutMode = $derived(cfg.filter_bar_layout === 'single' ? 'single' : 'wrap');
  let editorOpen = $state(false), editIndex = $state<number | null>(null);
  let draftLabel = $state(''), draftTag = $state(''), draftRule = $state(''), filterKw = $state(''), filterErr = $state('');

  let totalVisible = $derived(BUILTINS.filter((b) => !hiddenSet.has(b.id)).length + customTabs.filter((c) => c.enabled).length + 1);
  let presetOptions = $derived<SelectOption[]>(
    PRESETS.filter((p) => !customTabs.some((c) => c.id === p[0] || c.tag.toLowerCase() === p[3])).map((p) => ({ value: p[0], label: lang === 'en' ? p[2] : p[1], hint: p[3] })),
  );
  let visibleCustom = $derived.by(() => {
    const q = filterKw.trim().toLowerCase();
    return customTabs.map((tab, index) => ({ tab, index })).filter(({ tab }) => !q || tab.label.toLowerCase().includes(q) || tab.tag.toLowerCase().includes(q));
  });

  function toggleBuiltin(id: string) {
    const next = new Set(hiddenSet);
    if (next.has(id)) next.delete(id); else next.add(id);
    onUpdateFilters([...next], customTabs);
  }
  function addPresetById(id: string) {
    const p = PRESETS.find((x) => x[0] === id); if (!p) return;
    if (customTabs.length >= MAX_CUSTOM) { filterErr = t(`已达 ${MAX_CUSTOM} 个上限`, `Max ${MAX_CUSTOM}`); return; }
    filterErr = '';
    onUpdateFilters([...hiddenSet], [...customTabs, { id: p[0], label: lang === 'en' ? p[2] : p[1], tag: p[3], extensions: p[4] ? p[4].split(';') : [], everything_expr: p[5], enabled: true }]);
  }
  function openEdit(i: number) {
    const x = customTabs[i]; if (!x) return;
    editIndex = i; draftLabel = x.label; draftTag = x.tag; draftRule = x.extensions.length ? x.extensions.join(';') : x.everything_expr;
    filterErr = ''; editorOpen = true;
  }
  function removeCustom(i: number) {
    if (editIndex === i) editorOpen = false; else if (editIndex !== null && editIndex > i) editIndex -= 1;
    onUpdateFilters([...hiddenSet], customTabs.filter((_, k) => k !== i));
  }
  function moveCustom(i: number, d: -1 | 1) {
    const j = i + d; if (j < 0 || j >= customTabs.length) return;
    const arr = [...customTabs]; [arr[i], arr[j]] = [arr[j], arr[i]];
    if (editIndex === i) editIndex = j;
    onUpdateFilters([...hiddenSet], arr);
  }
  function saveEditor() {
    const label = draftLabel.trim(), rawTag = draftTag.trim().replace(/^@+/, ''), rule = draftRule.trim();
    if (!label || !rawTag || !rule) { filterErr = t('请填写名称、@词 与规则', 'Fill label, @tag and rule'); return; }
    const tag = `@${rawTag.toLowerCase()}`, isExpr = /[: >]/.test(rule);
    const extensions = isExpr ? [] : rule.split(/[;,\s]+/).map((s) => s.trim().replace(/^\.+/, '').toLowerCase()).filter(Boolean).slice(0, 24);
    const expr = isExpr ? rule : '';
    if (!extensions.length && !expr) { filterErr = t('规则格式无效', 'Invalid rule'); return; }
    if (editIndex !== null && customTabs[editIndex]) {
      onUpdateFilters([...hiddenSet], customTabs.map((x, k) => (k === editIndex ? { ...x, label, tag, extensions, everything_expr: expr } : x)));
      editorOpen = false; filterErr = ''; return;
    }
    if (customTabs.length >= MAX_CUSTOM) { filterErr = t(`已达 ${MAX_CUSTOM} 个上限`, `Max ${MAX_CUSTOM}`); return; }
    if (customTabs.some((c) => c.tag.toLowerCase() === tag)) { filterErr = `${tag} ${t('已存在', 'exists')}`; return; }
    onUpdateFilters([...hiddenSet], [...customTabs, { id: `c_${Date.now().toString(36)}`, label, tag, extensions, everything_expr: expr, enabled: true }]);
    editorOpen = false; filterErr = '';
  }
  const ruleText = (tab: CustomFilterTab) => (tab.extensions.length ? tab.extensions.join(' · ') : tab.everything_expr);
</script>

<div class="tab-head"><h2>{tr(lang, 'h_search')}</h2><p class="tab-lead">{tr(lang, 'lead_search')}</p></div>

<div class="t-card">
  <SettingRow label={tr(lang, 'lbl_apps_org')} desc={tr(lang, 'desc_apps_org')} checked={cfg.apps.auto_detect_desktop_organizers} ontoggle={(v) => { cfg.apps.auto_detect_desktop_organizers = v; onSave(0); }} />
  <SettingRow setting="app_depth" label={tr(lang, 'lbl_apps_depth')} desc={tr(lang, 'desc_apps_depth')} slider={[cfg.apps.extra_scan_depth, 1, 12, 1]} format={(v) => t(`${v} 层`, `${v} lvl`)} onslide={(v) => { cfg.apps.extra_scan_depth = v; onSave(160); }} />
  <div class="t-row col-row" data-setting="app_dirs">
    <div class="col-head">
      <div><div class="t-label">{tr(lang, 'lbl_apps_dirs')}</div><div class="t-desc">{tr(lang, 'desc_apps_dirs')}</div></div>
      <button class="t-btn t-btn-secondary t-btn-md" onclick={() => postHost({ cmd: 'pick_folder' })}><Icon name="FolderPlus" size={14} />{tr(lang, 'btn_browse_dir')}</button>
    </div>
    {#if !cfg.apps.extra_dirs.length}<div class="empty-box">{tr(lang, 'dirs_empty')}</div>
    {:else}
      <div class="dir-list">
        {#each cfg.apps.extra_dirs as dir, idx}
          <div class="dir-item"><Icon name="FolderOpen" size={14} /><span class="dir-txt" title={dir}>{dir}</span><button class="t-btn t-btn-danger t-btn-sm" onclick={() => { cfg.apps.extra_dirs = cfg.apps.extra_dirs.filter((_, i) => i !== idx); onSave(0); }}><Icon name="Trash2" />{tr(lang, 'del')}</button></div>
        {/each}
      </div>
    {/if}
    {#if folderErr}<div class="err-msg">{folderErr}</div>{/if}
  </div>
</div>

<div class="t-card" style="margin-top:14px">
  <SettingRow setting="ev_limits" label={tr(lang, 'lbl_ev_global')} desc={tr(lang, 'desc_ev_global')} slider={[cfg.everything.max_global_results, 0, 10, 1]} format={(v) => (v === 0 ? t('关闭', 'Off') : t(`${v} 条`, `${v}`))} onslide={(v) => { cfg.everything.max_global_results = v; onSave(160); }} />
  <SettingRow label={tr(lang, 'lbl_ev_ded')} desc={tr(lang, 'desc_ev_ded')} slider={[cfg.everything.max_dedicated_results, 10, 50, 5]} format={(v) => t(`${v} 条`, `${v}`)} onslide={(v) => { cfg.everything.max_dedicated_results = v; onSave(160); }} />
  <div class="t-row col-row" data-setting="ev_filter">
    <div><div class="t-label">{tr(lang, 'lbl_ev_filter')}</div><div class="t-desc">{tr(lang, 'desc_ev_filter')}</div></div>
    <div class="chip-grid">
      {#each evPresets as p}
        <button class="t-chip {activeEvTokens.has(p.tok) ? 'is-on' : ''}" onclick={() => toggleEvToken(p.tok)}>{activeEvTokens.has(p.tok) ? '✓ ' : '+ '}{lang === 'en' ? p.en : p.zh}</button>
      {/each}
    </div>
    <details class="adv-sub" data-ev-advanced data-setting="ev_syntax">
      <summary class="adv-sum"><span class="adv-sum-left">{t('高级自定义过滤语法', 'Advanced Filter Syntax')}</span>{#if cfg.everything.extra_filter.trim()}<span class="t-pill">{t('已启用', 'Active')}</span>{/if}</summary>
      <div class="adv-body">
        <input class="s-inp" value={cfg.everything.extra_filter} placeholder="!*.tmp !node_modules" oninput={(e) => { cfg.everything.extra_filter = (e.currentTarget as HTMLInputElement).value; onSave(180); }} />
        <div class="t-desc" style="margin-top:6px">{cfg.everything.extra_filter.trim() ? t('以 ! 开头排除匹配项，空格分隔。', '! excludes matching paths (space-separated).') : tr(lang, 'ev_filter_none')}</div>
      </div>
    </details>
  </div>
</div>

<div class="t-card" style="margin-top:14px">
  <div class="t-row">
    <div><div class="t-label">{t('搜索分类栏与排版', 'Filter Bar & Layout')} <span class="t-pill" style="margin-left:6px">{totalVisible} {t('启用', 'on')}</span></div><div class="t-desc">{t('支持多行换行或单行 +N 折叠；Ctrl+Tab / Ctrl+1..9 切换', 'Wrap up to 3 rows or +N collapse; Ctrl+Tab / 1..9')}</div></div>
    <Segmented value={layoutMode} options={[{ value: 'wrap', label: t('多行换行', 'Wrap') }, { value: 'single', label: t('单行 +N', '1-Row') }]} onchange={(v) => onUpdateFilters([...hiddenSet], customTabs, v)} />
  </div>
  <div class="t-row col-row">
    <div class="t-label">{t('内置基础分类', 'Built-in Categories')} <span class="t-desc" style="display:inline;margin-left:6px">{t('点击切换显隐 · 「全部」常驻', 'Click to toggle · All pinned')}</span></div>
    <div class="chip-grid">
      <span class="fc-lock">{t('✓ 全部（常驻）', '✓ All')}</span>
      {#each BUILTINS as b}{@const on = !hiddenSet.has(b.id)}<button class="t-chip {on ? 'fc-on' : 'fc-off'}" onclick={() => toggleBuiltin(b.id)}>{on ? '✓ ' : ''}{lang === 'en' ? b.en : b.zh}</button>{/each}
    </div>
  </div>
  <div class="t-row col-row" data-setting="custom_tabs">
    <div class="fc-head">
      <div><div class="t-label">{t('自定义扩展标签', 'Custom Filter Tabs')} <span class="t-pill" style="margin-left:6px">{customTabs.length} / {MAX_CUSTOM}</span></div><div class="t-desc">{t('搜索框打 @词 即刻过滤，支持后缀列表或 Everything 规则', 'Type @tag to filter by extensions or Everything rules')}</div></div>
      <div class="row-actions">
        {#if presetOptions.length}<Select class="fc-preset-sel" value="" size="sm" align="right" minWidth="136px" placeholder={t('+ 添加预设…', '+ Preset…')} options={presetOptions} onchange={addPresetById} />{/if}
        <button class="t-btn t-btn-{editorOpen && editIndex === null ? 'primary' : 'secondary'} t-btn-sm" onclick={() => { if (editorOpen && editIndex === null) editorOpen = false; else { editIndex = null; draftLabel = draftTag = draftRule = filterErr = ''; editorOpen = true; } }}>{t('+ 新建标签', '+ New')}</button>
      </div>
    </div>
    {#if customTabs.length >= 6}<Input size="sm" type="search" placeholder={t('筛选标签或 @词…', 'Filter tags…')} bind:value={filterKw} />{/if}
    {#if !customTabs.length}<div class="fc-empty">{t('暂无自定义标签，可从右上角预设快加或新建。', 'No custom tabs yet.')}</div>
    {:else}
      <div class="fc-list">
        {#each visibleCustom as { tab, index }}
          <div class="fc-row {tab.enabled ? '' : 'is-off'}">
            <Switch checked={tab.enabled} ariaLabel={tab.label} onchange={(v) => onUpdateFilters([...hiddenSet], customTabs.map((x, k) => (k === index ? { ...x, enabled: v } : x)))} />
            <span class="fc-lbl">{tab.label}</span><span class="t-kbd">{tab.tag}</span><span class="fc-rule mono" title={ruleText(tab)}>{ruleText(tab)}</span>
            <div class="fc-acts">
              <button class="hk-pill" disabled={index === 0} onclick={() => moveCustom(index, -1)}>↑</button>
              <button class="hk-pill" disabled={index >= customTabs.length - 1} onclick={() => moveCustom(index, 1)}>↓</button>
              <button class="hk-pill" onclick={() => openEdit(index)}>{t('编辑', 'Edit')}</button>
              <button class="hk-pill" onclick={() => removeCustom(index)}>{t('移除', 'Del')}</button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
    {#if editorOpen}
      <div class="fc-ed">
        <div class="fc-grid">
          <input class="s-inp" maxlength="16" placeholder={t('名称（如 设计稿）', 'Label')} bind:value={draftLabel} style="font-family:inherit" />
          <input class="s-inp" maxlength="16" placeholder="@tag" bind:value={draftTag} />
          <input class="s-inp" maxlength="120" placeholder="psd;fig / dm:today / folder:" bind:value={draftRule} />
        </div>
        <div class="fc-ed-foot">
          <div class="chip-grid">{#each RULE_TPLS as tpl}<button class="t-chip" onclick={() => (draftRule = tpl[0])}>{lang === 'en' ? tpl[2] : tpl[1]}</button>{/each}</div>
          <div class="row-actions">
            <button class="t-btn t-btn-ghost t-btn-sm" onclick={() => (editorOpen = false)}>{t('取消', 'Cancel')}</button>
            <button class="t-btn t-btn-primary t-btn-sm" onclick={saveEditor}>{editIndex !== null ? t('保存修改', 'Save') : t('确认添加', 'Add')}</button>
          </div>
        </div>
        {#if filterErr}<div class="fc-err">{filterErr}</div>{/if}
      </div>
    {/if}
  </div>
</div>
