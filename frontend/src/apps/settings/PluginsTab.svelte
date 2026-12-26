<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { isPluginEnabled, localizePermission, localizeRuntime } from '../../lib/defaults';
  import { postHost } from '../../lib/ipc';
  import { tr, type Lang } from '../../lib/i18n';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import type { PluginEntry, PluginHotkeyDecl, PluginSettingField, SelectOption } from '../../lib/types';
  import HotkeyRecorder from '../../lib/ui/HotkeyRecorder.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import Slider from '../../lib/ui/Slider.svelte';
  import Switch from '../../lib/ui/Switch.svelte';
  import SettingRow from './SettingRow.svelte';

  let {
    st, lang, officialIcons = {}, pluginsDir, expandedId,
    onCheckHealth, onToggleExpand, onTogglePlugin, onUpdatePluginConfig, onResetPluginConfig, onJumpHotkeys,
  }: {
    st: SettingsRuntimeState; lang: Lang; officialIcons?: Record<string, string>; pluginsDir: string; expandedId: string | null;
    onCheckHealth: () => void; onToggleExpand: (id: string | null) => void;
    onTogglePlugin: (id: string, enabled: boolean) => void;
    onUpdatePluginConfig: (hotkeys: Record<string, string>, settings: Record<string, Record<string, string | number | boolean>>, displayModes?: Record<string, string>) => void;
    onResetPluginConfig: (pluginId: string) => void;
    onJumpHotkeys: () => void;
  } = $props();

  let filterText = $state(''), filterCat = $state('all'), secretDrafts = $state<Record<string, string>>({});
  let isEn = $derived(lang === 'en');
  const t = (zh: string, en: string) => (isEn ? en : zh);
  const HK_PRESETS: SelectOption[] = ['Alt+N', 'Alt+O', 'Alt+M', 'Ctrl+Alt+N', 'Ctrl+Shift+M'].map((v) => ({ value: v, label: v }));

  let filteredPlugins = $derived.by(() => {
    const q = filterText.trim().toLowerCase();
    return st.plugins.filter((p) => (filterCat === 'all' || (p.category || 'productivity') === filterCat) && (!q || `${p.id} ${p.name} ${(p.keywords || []).join(' ')} ${p.description || ''}`.toLowerCase().includes(q)));
  });

  let selectedPlugin = $derived(expandedId ? st.plugins.find((p) => p.id.toLowerCase() === expandedId.toLowerCase()) || null : null);
  const hasDrawer = (p: PluginEntry) => !!(p.declared_hotkeys?.length || p.settings_schema?.length || p.declared_permissions?.length || p.has_ui || p.display_mode);
  const resolveIcon = (p: PluginEntry) => p.icon_url || officialIcons[p.id.toLowerCase()] || officialIcons[p.id] || '';
  const modeBadge = (p: PluginEntry) => {
    const eff = (st.cfg.plugin_display_modes || {})[p.id.toLowerCase()] || p.display_mode || '';
    return eff === 'inline' ? t('内嵌', 'Inline') : eff === 'window' ? t('独立窗', 'Window') : '';
  };

  function onChangeDisplayMode(pluginId: string, mode: string) {
    const next = { ...(st.cfg.plugin_display_modes || {}) };
    if (mode === 'inline' || mode === 'window') next[pluginId] = mode; else delete next[pluginId];
    onUpdatePluginConfig({ ...(st.cfg.plugin_hotkeys || {}) }, { ...(st.cfg.plugin_settings || {}) }, next);
  }
  function onChangeSetting(pluginId: string, key: string, value: string | number | boolean) {
    const next = { ...(st.cfg.plugin_settings || {}) };
    next[pluginId] = { ...(next[pluginId] || {}), [key]: value };
    onUpdatePluginConfig({ ...(st.cfg.plugin_hotkeys || {}) }, next);
  }
  function togglePerm(p: PluginEntry, perm: string, allowed: boolean) {
    const next = new Set(p.granted_permissions || []);
    if (allowed) next.add(perm); else next.delete(perm);
    p.granted_permissions = [...next];
    postHost({ cmd: 'set_plugin_permission', plugin_id: p.id, permission: perm, allowed });
  }
  function currentVal(p: PluginEntry, f: PluginSettingField): string | number | boolean {
    const pidLow = p.id.toLowerCase(), bag = (st.cfg.plugin_settings || {})[pidLow] || (st.cfg.plugin_settings || {})[p.id];
    if (bag && f.key in bag) return bag[f.key]!;
    if (f.default !== undefined) return f.default;
    return f.type === 'bool' ? false : f.type === 'number' ? (f.min ?? 0) : '';
  }
  function saveSecretField(pidLow: string, fieldKey: string) {
    const val = (secretDrafts[fieldKey] || '').trim();
    if (!val) return;
    postHost({ cmd: 'set_secret', key: `plugin:${pidLow}:${fieldKey}`, value: val });
    secretDrafts = { ...secretDrafts, [fieldKey]: '' };
  }
</script>

{#snippet plugMeta(p: PluginEntry, lg: boolean)}
  {@const iconSrc = resolveIcon(p)}
  {@const mTag = modeBadge(p)}
  <div class="plug-avatar {lg ? 'lg' : ''}">{#if iconSrc}<img src={iconSrc} alt={p.id} width={lg ? 40 : 32} height={lg ? 40 : 32} />{:else}<span>{p.name.slice(0, 1)}</span>{/if}</div>
  <div class="mod-info" style="flex:1">
    <div class="mod-top">
      <span class="t-label" style={lg ? 'font-size:15px' : undefined}>{p.name}</span>
      {#if p.keywords?.length}<span class="t-pill">{p.keywords.join(' / ')}</span>{/if}
      {#if mTag}<span class="t-pill">{mTag}</span>{/if}
      <span class="t-pill">{localizeRuntime(p.runtime, isEn)} · {p.max_memory_mb} MB</span>
      <span class="plug-id">{p.id} · v{p.version}</span>
    </div>
    {#if p.description}<div class="t-desc">{p.description}</div>{/if}
  </div>
{/snippet}

{#if selectedPlugin}
  {@const p = selectedPlugin}
  {@const pidLow = p.id.toLowerCase()}
  {@const enabled = isPluginEnabled(st.cfg, p.id)}
  {@const hotkeys = p.declared_hotkeys || []}
  {@const fields = p.settings_schema || []}
  {@const visibleFields = fields.filter((f) => { if (!f.visible_if) return true; const tg = fields.find((x) => x.key === f.visible_if!.key); return (tg ? currentVal(p, tg) : ((st.cfg.plugin_settings || {})[pidLow] || {})[f.visible_if.key]) === f.visible_if.equals; })}
  {@const events = p.declared_events || []}
  {@const defLabel = p.display_mode === 'inline' ? t('默认(内嵌)', 'Auto(Inline)') : p.display_mode === 'window' ? t('默认(独立窗)', 'Auto(Window)') : t('默认', 'Auto')}
  {@const plugSec = st.secretsStatus.plugins || {}}
  {@const plugHk = st.hotkeyHealth.plugins || {}}
  <div class="plug-detail-wrap" data-plugin-detail={p.id}>
    <div class="t-card mod-card plug-hero">
      <div class="plug-nav">
        <button class="cfg-pill" data-back-plugins onclick={() => onToggleExpand(null)}><Icon name="ChevronLeft" /><span>{t('返回全部插件', 'All Plugins')}</span></button>
        <div class="plug-nav-acts">
          {#if p.update_available && p.update_source && p.update_sha256}
            <button class="cfg-pill upd-btn" onclick={() => postHost({ cmd: 'install_plugin', plugin_id: p.id, source: p.update_source!, sha256: p.update_sha256! })}>↑ v{p.latest_version}</button>
          {/if}
          {#if p.has_ui}
            <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'open_plugin_ui', plugin_id: p.id, query: '' })}><Icon name="ExternalLink" size={12} />{t('打开工作台', 'Workbench')}</button>
          {/if}
          <Switch checked={enabled} ariaLabel={p.name} onchange={(v) => onTogglePlugin(p.id, v)} />
        </div>
      </div>
      <div class="mod-row {enabled ? '' : 'is-off'}" style="padding:2px 0">{@render plugMeta(p, true)}</div>
      {#if !enabled}<div class="plug-off-note"><Icon name="PowerOff" /><span>{t('插件已停用，开启右上角开关恢复。', 'Plugin disabled; toggle switch above to re-enable.')}</span></div>{/if}
    </div>

    {#if p.declared_permissions?.length}
      <div class="t-card mod-card">
        <div class="v2-sec-title" style="margin-bottom:8px"><Icon name="ShieldCheck" /><span>{t('权限与能力授权', 'Permissions')}</span></div>
        <div class="perm-strip" style="border-bottom:0;margin-bottom:0;padding-bottom:0">
          {#each p.declared_permissions as perm}
            <div class="perm-item"><Switch checked={(p.granted_permissions || []).includes(perm)} onchange={(v) => togglePerm(p, perm, v)} /><span>{localizePermission(perm, isEn)}</span></div>
          {/each}
        </div>
      </div>
    {/if}

    <div class="v2-drawer is-detail" data-plugin-drawer={p.id}>
      <div class="v2-sec">
        <div class="v2-sec-title"><Icon name="AppWindow" /><span>{t('窗口呈现形式', 'Presentation Mode')}</span></div>
        <div class="v2-row" style="border-top:0;padding-top:2px">
          <div class="v2-meta"><div class="v2-lbl">{t('运行显示位置', 'Placement')}</div><div class="v2-desc">{t('搜索右侧内嵌或独立窗口', 'Inline preview or standalone window')}</div></div>
          <Segmented value={(st.cfg.plugin_display_modes || {})[pidLow] || 'auto'} options={[{ value: 'auto', label: defLabel }, { value: 'inline', label: t('搜索结果内嵌', 'Inline') }, { value: 'window', label: t('独立窗口', 'Window') }]} onchange={(m) => onChangeDisplayMode(pidLow, m)} />
        </div>
      </div>

      {#if hotkeys.length}
        <div class="v2-sec">
          <div class="v2-sec-title"><Icon name="Keyboard" /><span>{t('插件全局快捷键', 'Global Shortcuts')}</span></div>
          {#each hotkeys as hk}
            {@const hkMap = st.cfg.plugin_hotkeys || {}}
            {@const sk = `${pidLow}:${hk.id.toLowerCase()}`}
            {@const curHk = sk in hkMap ? String(hkMap[sk] ?? '') : String((hk as PluginHotkeyDecl).default_hotkey ?? '')}
            <div class="v2-row">
              <div class="v2-meta"><div class="v2-lbl">{hk.label}</div><div class="v2-desc">{hk.trigger_query ? t(`预填「${hk.trigger_query.trim()}」`, `Prefills "${hk.trigger_query}"`) : hk.capture_selection ? t('读取选中文本并触发', 'Reads selection & runs') : t('直接触发动作', 'Triggers directly')}</div></div>
              <HotkeyRecorder {lang} value={curHk} presets={HK_PRESETS} allowDisable={true} status={plugHk[sk]} disabledLabel={t('未绑定', 'Unbound')} onJumpDoctor={onJumpHotkeys} onchange={(spec) => onUpdatePluginConfig({ ...(st.cfg.plugin_hotkeys || {}), [sk]: spec.trim() }, { ...(st.cfg.plugin_settings || {}) })} />
            </div>
          {/each}
        </div>
      {/if}

      {#if visibleFields.length}
        <div class="v2-sec">
          <div class="v2-sec-title"><Icon name="SlidersHorizontal" /><span>{t('插件参数', 'Parameters')}</span></div>
          {#each visibleFields as f, idx}
            {#if f.section && f.section !== (idx > 0 ? (visibleFields[idx - 1]?.section || '') : '')}<div class="v3-section">{f.section}</div>{/if}
            {@const val = currentVal(p, f)}
            {@const sKey = `plugin:${pidLow}:${f.key}`}
            {@const secretConfigured = f.type === 'secret' && !!plugSec[sKey]}
            <div class="v2-row">
              <div class="v2-meta">
                <div class="v2-lbl-row">
                  <span class="v2-lbl">{f.label}</span>
                  {#if f.type === 'secret'}<span class="t-pill {secretConfigured ? 'is-ok' : ''}"><Icon name="KeyRound" size={10} />{secretConfigured ? t('已加密保存', 'Encrypted') : t('未配置', 'Not set')}</span>{/if}
                </div>
                {#if f.description}<div class="v2-desc">{f.description}</div>{/if}
              </div>
              <div class="v2-ctrl">
                {#if f.type === 'bool'}<Switch checked={Boolean(val)} ariaLabel={`${p.id}:${f.key}`} onchange={(v) => onChangeSetting(pidLow, f.key, v)} />
                {:else if f.type === 'number'}<Slider value={Number(val)} min={f.min ?? 0} max={f.max ?? 100} step={f.step ?? 1} oninput={(v) => onChangeSetting(pidLow, f.key, v)} />
                {:else if f.type === 'select'}<Select size="sm" align="right" minWidth="168px" value={String(val)} options={f.options || []} onchange={(v) => onChangeSetting(pidLow, f.key, v)} />
                {:else if f.type === 'hotkey'}<HotkeyRecorder {lang} value={String(val)} presets={f.presets?.length ? f.presets.map((pr) => ({ value: pr, label: pr })) : HK_PRESETS} allowDisable={true} disabledLabel={t('未绑定', 'Unbound')} onchange={(spec) => onChangeSetting(pidLow, f.key, spec)} />
                {:else if f.type === 'secret'}
                  <div class="v3-inline">
                    <div class="v2-input sm"><Input size="sm" type="password" value={secretDrafts[f.key] || ''} placeholder={secretConfigured ? t('输入新密钥覆盖…', 'Overwrite…') : (f.placeholder || 'sk-...')} oninput={(v) => (secretDrafts = { ...secretDrafts, [f.key]: v })} /></div>
                    <button class="t-btn t-btn-primary t-btn-sm" onclick={() => saveSecretField(pidLow, f.key)}>{t('加密保存', 'Save')}</button>
                    {#if secretConfigured}<button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'delete_secret', key: sKey })}><Icon name="Trash2" size={12} /></button>{/if}
                  </div>
                {:else if f.type === 'dir' || f.type === 'file'}
                  <div class="v3-inline">
                    <div class="v2-input sm"><input class="s-inp" value={String(val)} placeholder={f.placeholder || ''} oninput={(e) => onChangeSetting(pidLow, f.key, (e.currentTarget as HTMLInputElement).value)} /></div>
                    <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'pick_plugin_path', plugin_id: pidLow, key: f.key, kind: f.type })}><Icon name="FolderOpen" size={12} />{f.type === 'file' ? t('选文件', 'File…') : t('选目录', 'Dir…')}</button>
                  </div>
                {:else}
                  <div class="v2-input"><input class="s-inp" value={String(val)} placeholder={f.placeholder || ''} oninput={(e) => onChangeSetting(pidLow, f.key, (e.currentTarget as HTMLInputElement).value)} /></div>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {/if}

      {#if events.length || p.has_ui || (p.tray_actions_count || 0) > 0 || (p.file_actions_count || 0) > 0}
        <div class="v2-events">
          <Icon name="Zap" size={12} /><span>{t('扩展钩子：', 'Hooks:')}</span>
          {#if p.has_ui}<span class="t-pill">Hybrid UI</span>{/if}
          {#if (p.tray_actions_count || 0) > 0}<span class="t-pill">{t(`${p.tray_actions_count} 项托盘`, `${p.tray_actions_count} tray`)}</span>{/if}
          {#if (p.file_actions_count || 0) > 0}<span class="t-pill">{t(`${p.file_actions_count} 项文件`, `${p.file_actions_count} file`)}</span>{/if}
          {#each events as ev}<span class="t-pill">{ev}</span>{/each}
        </div>
      {/if}
    </div>

    <div class="t-card plug-reset-bar">
      <div class="t-desc">{t('恢复该插件默认参数、热键与显示形式（保留加密密钥）。', 'Restore defaults for this plugin (encrypted keys kept).')}</div>
      <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => onResetPluginConfig(p.id)}><Icon name="RotateCcw" size={12} />{t('恢复默认', 'Reset')}</button>
    </div>
  </div>
{:else}
  {@const hr = st.pluginHealth as { summary?: { total: number; healthy: number; warnings: number; updates: number }; mirrors?: Array<{ ok: boolean; latency_ms: number; detail: string }> } | null}
  <div class="t-card mod-card" style="margin-bottom:12px">
    <div class="filter-bar">
      <div style="flex:1;min-width:180px"><Input bind:value={filterText} size="sm" type="search" placeholder={t('检索已安装插件…', 'Filter installed plugins…')} /></div>
      <Select size="sm" minWidth="136px" value={filterCat} options={[
        { value: 'all', label: t('全部分类', 'All') }, { value: 'productivity', label: t('效率工具', 'Productivity') },
        { value: 'docs', label: t('文档笔记', 'Docs') }, { value: 'ai', label: 'AI & OCR' },
        { value: 'media', label: t('截图图像', 'Media') }, { value: 'dev', label: t('开发调试', 'Dev') },
      ]} onchange={(v) => (filterCat = v)} />
      <button class="t-btn t-btn-secondary t-btn-sm" disabled={st.checkingPluginHealth} onclick={onCheckHealth}><Icon name="ShieldCheck" />{st.checkingPluginHealth ? '…' : t('一键体检', 'Health')}</button>
    </div>
    {#if hr?.summary}
      {@const s = hr.summary}
      <div class="health-bar">
        <span class="t-pill {s.warnings === 0 ? 'upd-btn' : ''}">{t(`健康 ${s.healthy}/${s.total}`, `${s.healthy}/${s.total} ok`)}</span>
        {#if s.updates > 0}<span class="t-pill upd-btn">{t(`${s.updates} 项可升级`, `${s.updates} updates`)}</span>{/if}
        {#each hr.mirrors || [] as m}<span class="t-pill">{m.ok ? '✓' : '✗'} {m.detail} ({m.latency_ms}ms)</span>{/each}
      </div>
    {/if}
  </div>

  <div class="t-card mod-card">
    <div class="sec-head"><Icon name="Layers" size={14} class="sec-ico" /><span>{t(`已安装插件（${filteredPlugins.length}）`, `Installed (${filteredPlugins.length})`)}</span></div>
    {#if !filteredPlugins.length}<div class="empty-plug">{t('无匹配插件，可在「插件市场」按需安装。', 'No matching plugins.')}</div>
    {:else}{#each filteredPlugins as p}
      {@const enabled = isPluginEnabled(st.cfg, p.id)}
      <div class="mod-item">
        <div class="mod-row {enabled ? '' : 'is-off'}">
          {@render plugMeta(p, false)}
          <div class="mod-acts">
            {#if p.update_available && p.update_source && p.update_sha256}
              <button class="cfg-pill upd-btn" onclick={() => postHost({ cmd: 'install_plugin', plugin_id: p.id, source: p.update_source!, sha256: p.update_sha256! })}>↑ v{p.latest_version}</button>
            {/if}
            {#if hasDrawer(p)}
              <button class="cfg-pill" data-config-plugin={p.id} onclick={() => { onToggleExpand(p.id); document.querySelector('.scroll')?.scrollTo?.(0, 0); }}>
                <Icon name="SlidersHorizontal" size={11} /><span>{t('配置', 'Settings')}</span><Icon name="ChevronRight" size={11} />
              </button>
            {/if}
            <Switch checked={enabled} ariaLabel={p.name} onchange={(v) => onTogglePlugin(p.id, v)} />
          </div>
        </div>
      </div>
    {/each}{/if}
  </div>

  <div class="t-card" style="margin-top:14px">
    <SettingRow label={tr(lang, 'lbl_cfg_path')} desc={st.configPath}>
      <button class="t-btn t-btn-secondary t-btn-md" onclick={() => st.configPath && postHost({ cmd: 'open_path', path: st.configPath })}><Icon name="FileCode" size={14} />{tr(lang, 'btn_open_cfg')}</button>
    </SettingRow>
    <SettingRow label={tr(lang, 'lbl_plug_dir')} desc={pluginsDir}>
      <button class="t-btn t-btn-secondary t-btn-md" onclick={() => pluginsDir && postHost({ cmd: 'open_path', path: pluginsDir })}><Icon name="FolderOpen" size={14} />{tr(lang, 'btn_open_plug')}</button>
    </SettingRow>
  </div>
{/if}
