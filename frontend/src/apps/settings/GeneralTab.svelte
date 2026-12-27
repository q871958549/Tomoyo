<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import type { TomoyoConfig } from '../../lib/types';
  import { tr, type Lang } from '../../lib/i18n';
  import HotkeyRecorder from '../../lib/ui/HotkeyRecorder.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import SettingRow from './SettingRow.svelte';

  let {
    st, lang, platform = '', onLanguageChange, onAutostartChange,
    onToggleSyncPreview, onRefreshSyncPreview, onRestoreSnapshot, onJumpDoctor, onSave,
  }: {
    st: SettingsRuntimeState; lang: Lang; platform?: string;
    onLanguageChange: (code: Lang) => void; onAutostartChange: (checked: boolean) => void;
    onToggleSyncPreview: () => void; onRefreshSyncPreview: () => void; onRestoreSnapshot: (id: string) => void;
    onJumpDoctor: () => void; onSave: (delayMs?: number) => void;
  } = $props();

  let fileInput: HTMLInputElement | undefined = $state();
  let isEn = $derived(lang === 'en'), isLinux = $derived(platform === 'linux');
  const t = (zh: string, en: string) => (isEn ? en : zh);
  let sp = $derived(st.cfg.super_panel ?? { enabled: true, hotkey: 'Alt+Q', trigger_mode: 'right_hold', hold_ms: 320, auto_translate_selection: true, excluded_apps: [] });

  const spPresets = ['Alt+Q', 'Alt+E', 'Ctrl+Alt+Q', 'F2'].map((v) => ({ value: v, label: v }));
  const mainPresets = ['Alt+Space', 'Ctrl+Space', 'Ctrl+Shift+Space', 'Alt+Q'].map((v) => ({ value: v, label: v }));
  const patchSp = (patch: Partial<NonNullable<TomoyoConfig['super_panel']>>, ms = 0) => { st.cfg.super_panel = { ...sp, ...patch }; onSave(ms); };
  const fmtTs = (u?: number | null) => { if (!u) return ''; try { return new Date(u * 1000).toLocaleString(); } catch { return ''; } };

  async function onPickBackupFile(ev: Event) {
    const inp = ev.currentTarget as HTMLInputElement, f = inp.files?.[0];
    if (!f) return;
    const json = await f.text(); inp.value = '';
    postHost({ cmd: 'import_config_backup', json });
  }
</script>

<div class="tab-head"><h2>{tr(lang, 'h_general')}</h2><p class="tab-lead">{tr(lang, 'lead_general')}</p></div>

<div class="t-card">
  <SettingRow setting="lang" label={tr(lang, 'lbl_lang')} desc={tr(lang, 'desc_lang')}>
    <Segmented value={lang} options={[{ value: 'zh', label: '简体中文' }, { value: 'en', label: 'English' }]} onchange={(v) => onLanguageChange(v === 'en' ? 'en' : 'zh')} />
  </SettingRow>
  <SettingRow setting="main_hk" label={tr(lang, 'lbl_hotkey')} desc={tr(lang, 'desc_hotkey')}>
    <HotkeyRecorder {lang} value={st.cfg.hotkey} presets={mainPresets} status={st.hotkeyHealth.main} {onJumpDoctor} onchange={(v) => { st.cfg.hotkey = v; onSave(0); }} />
  </SettingRow>
  <SettingRow setting="autostart" label={tr(lang, 'lbl_autostart')} desc={tr(lang, 'desc_autostart')} checked={st.autostart} ontoggle={onAutostartChange} />
  <SettingRow setting="autopreview" label={tr(lang, 'lbl_autopreview')} desc={tr(lang, 'desc_autopreview')} checked={st.cfg.auto_preview} ontoggle={(v) => { st.cfg.auto_preview = v; onSave(0); }} />
  <SettingRow setting="filter_bar" label={tr(lang, 'lbl_filter_bar')} desc={tr(lang, 'desc_filter_bar')} checked={st.cfg.show_filter_bar} ontoggle={(v) => { st.cfg.show_filter_bar = v; onSave(0); }} />
  <SettingRow setting="hibernate" label={tr(lang, 'lbl_hibernate')} desc={tr(lang, 'desc_hibernate')} slider={[st.cfg.hibernate_delay_secs, 5, 120, 5]} format={(v) => `${v} s`} onslide={(v) => { st.cfg.hibernate_delay_secs = v; onSave(180); }} />
</div>

<div class="t-card" style="margin-top:14px">
  <SettingRow setting="super_panel"
    label={isLinux ? t('原生超级面板（全局快捷键唤起）', 'Native Super Panel (Global Shortcut)') : t('原生超级面板（鼠标长按唤起）', 'Native Super Panel (Mouse Trigger)')}
    desc={isLinux ? t('光标旁呼出快捷浮层，自动读取选中文本即刻翻译', 'Cursor popup via global shortcut or tray with instant translate') : t('光标旁无痕读取选中文本/文件即刻翻译，全屏远控自动避让', 'Cursor popup with selection translate & fullscreen auto-yield')}
    checked={sp.enabled}
    ontoggle={(v) => patchSp({ enabled: v })}
  />
  {#if sp.enabled}
    {#if isLinux}
      <SettingRow label={t('超级面板全局快捷键', 'Super Panel Shortcut')} desc={t('在光标旁即时呼出（也可从托盘打开）', 'Summons popup near cursor')}>
        <HotkeyRecorder {lang} value={sp.hotkey || 'Alt+Q'} presets={spPresets} onchange={(v) => patchSp({ hotkey: v })} />
      </SettingRow>
    {:else}
      <SettingRow label={t('唤起手势', 'Trigger Gesture')} desc={t('长按不干扰常规右键与中键；移动 >8px 自动取消', 'Hold keeps normal clicks intact; >8px move cancels')}>
        <Segmented value={sp.trigger_mode || 'right_hold'} options={[{ value: 'right_hold', label: t('长按右键', 'Right Hold') }, { value: 'middle_hold', label: t('长按中键', 'Middle Hold') }, { value: 'middle_click', label: t('单击中键', 'Middle Click') }]} onchange={(v) => patchSp({ trigger_mode: v })} />
      </SettingRow>
      {#if (sp.trigger_mode || 'right_hold') !== 'middle_click'}
        <SettingRow label={t('长按触发时长', 'Hold Duration')} desc={t('静止按住达该时长后呼出 (280–360 ms)', 'Stationary hold time (180–800 ms)')} slider={[sp.hold_ms, 180, 800, 20]} format={(v) => `${v} ms`} onslide={(v) => patchSp({ hold_ms: v }, 160)} />
      {/if}
    {/if}
    <SettingRow label={t('选中文本时自动内联翻译', 'Auto Inline Selection Translate')} desc={t('顶部直出译文卡片，点击即可复制', 'Shows inline translation with 1-click copy')} checked={sp.auto_translate_selection} ontoggle={(v) => patchSp({ auto_translate_selection: v })} />
  {/if}
</div>

<div class="t-card" style="margin-top:14px" data-sync-card>
  <SettingRow setting="sync_dir"
    label={t('免账号本地同步目录（OneDrive / 坚果云 / Git）', 'Zero-Account Local Sync Folder')}
    desc={st.syncDir ? t(`当前同步：${st.syncDir}（密钥与剪贴板留在本机）`, `Active: ${st.syncDir} (keys stay local)`) : t('将配置、短语与备忘录托管至本地网盘或 Git 跨机同步', 'Sync config, snippets & notes via local cloud/Git folder')}
  >
    <div class="bak-acts">
      <button class="t-btn t-btn-secondary t-btn-sm {st.syncOpen ? 'is-active' : ''}" data-toggle-sync-preview onclick={onToggleSyncPreview}><Icon name="Eye" />{t('预览同步差异 / 快照回退', 'Sync Diff & Rollback')}</button>
      <button class="t-btn t-btn-secondary t-btn-sm btn-pick-sync" onclick={() => postHost({ cmd: 'pick_sync_dir' })}><Icon name="FolderSync" />{t('选择目录…', 'Choose…')}</button>
      {#if st.syncDir}<button class="t-btn t-btn-ghost t-btn-sm" onclick={() => postHost({ cmd: 'clear_sync_dir' })}><Icon name="RotateCcw" />{t('恢复默认', 'Default')}</button>{/if}
    </div>
  </SettingRow>

  {#if st.syncOpen}
    {@const pv = st.syncPreview}
    <div class="t-row col-row sync-panel" data-sync-preview-panel>
      <div class="slot-head">
        <div class="mod-top">
          <span class="t-label">{t('跨设备 7 大分区同步差异预览', '7-Section Sync Diff Preview')}</span>
          {#if pv?.remote_exists}
            <span class="t-pill {pv.in_sync ? 'is-ok' : ''}">{pv.in_sync ? t('✓ 完全一致', '✓ In Sync') : t(`${pv.changed_sections.length} 个分区存在差异`, `${pv.changed_sections.length} section(s) differ`)}</span>
            {#if pv.remote_modified_unix}<span class="t-desc mono">{fmtTs(pv.remote_modified_unix)}</span>{/if}
          {:else}
            <span class="t-pill">{st.syncDir ? t('同步目录尚无 config.toml', 'No remote config.toml') : t('本机存储模式', 'Local mode')}</span>
          {/if}
        </div>
        <button class="cfg-pill" disabled={st.syncLoading} data-refresh-sync-preview onclick={onRefreshSyncPreview}><Icon name="RefreshCw" size={11} />{st.syncLoading ? '…' : t('刷新对比', 'Refresh')}</button>
      </div>

      {#if pv?.remote_exists && pv.changed_sections.length}
        <div class="sync-diffs">{#each pv.changed_sections as sec (sec.id)}<div class="sync-diff-row" data-sync-diff={sec.id}><span class="t-pill">{sec.title}</span><span class="t-desc mono">{sec.summary}</span></div>{/each}</div>
      {:else}
        <div class="t-desc">{pv?.remote_exists ? t('7 大核心配置分区与同步目录完全一致。', 'All 7 portable config sections match.') : t('接入同步目录后可预览分区差异，同步前自动留存回退快照。', 'Set a sync folder to preview section diffs before pull/push.')}</div>
      {/if}

      <div class="sync-snaps">
        <div class="v3-section" style="padding-top:2px">{t(`本机自动快照（最近 ${st.syncSnapshots.length}/5 份）`, `Local Snapshots (${st.syncSnapshots.length}/5)`)}</div>
        {#if !st.syncSnapshots.length}<div class="t-desc">{t('暂无快照，同步或刷新时自动留存。', 'No snapshots yet.')}</div>
        {:else}{#each st.syncSnapshots as snap (snap.id)}
          <div class="sync-snap-row" data-sync-snapshot={snap.id}>
            <div class="mod-top"><span class="t-kbd">{snap.id}</span><span class="t-desc">{fmtTs(snap.created_at_unix)} · {Math.max(0.1, snap.size_bytes / 1024).toFixed(1)} KB</span></div>
            <button class="cfg-pill" disabled={!!st.restoringSnap} data-restore-snapshot={snap.id} onclick={() => onRestoreSnapshot(snap.id)}><Icon name="RotateCcw" size={11} />{st.restoringSnap === snap.id ? '…' : t('一键回退', 'Rollback')}</button>
          </div>
        {/each}{/if}
      </div>
    </div>
  {/if}

  <SettingRow setting="backup" label={t('脱敏配置备份与一键换机迁移', 'Desensitized Config Backup')} desc={t('单文件 JSON 导出配置与短语（自动剥离加密密钥）', 'Single-file JSON export (API keys stripped)')}>
    <div class="bak-acts">
      <button class="t-btn t-btn-secondary t-btn-sm btn-export-backup" onclick={() => postHost({ cmd: 'export_config_backup' })}><Icon name="Download" />{t('导出备份', 'Export')}</button>
      <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => fileInput?.click()}><Icon name="Upload" />{t('导入恢复', 'Import')}</button>
      <input bind:this={fileInput} type="file" accept=".json,application/json" style="display:none" onchange={onPickBackupFile} />
    </div>
  </SettingRow>
</div>
