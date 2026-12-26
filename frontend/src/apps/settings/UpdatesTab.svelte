<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import tomoyoLogo from '../../assets/tomoyo-logo.png';
  import { postHost } from '../../lib/ipc';
  import { OFFICIAL_REPO, tr, type Lang } from '../../lib/i18n';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import type { ReleaseInfo } from '../../lib/types';
  import Select from '../../lib/ui/Select.svelte';
  import SettingRow from './SettingRow.svelte';

  let { st, lang, version, onCheckNow, onInstall, onSave }: {
    st: SettingsRuntimeState; lang: Lang; version: string;
    onCheckNow: () => void; onInstall: (rel: ReleaseInfo) => void; onSave: (delayMs?: number) => void;
  } = $props();

  let forceCustom = $state(false), customRepo = $state('');
  let repoMode = $derived<'official' | 'custom'>(forceCustom || (st.cfg.update.repo || OFFICIAL_REPO) !== OFFICIAL_REPO ? 'custom' : 'official');
  const t = (zh: string, en: string) => (lang === 'en' ? en : zh);

  $effect(() => { const r = st.cfg.update.repo || OFFICIAL_REPO; if (r !== OFFICIAL_REPO) customRepo = r; });

  function isValidRepo(r: string): boolean {
    const m = r.trim().match(/^([A-Za-z0-9._-]{1,64})\/([A-Za-z0-9._-]{1,100})$/);
    return !!m && !m[1].includes('..') && !m[2].includes('..');
  }

  let customInvalid = $derived(repoMode === 'custom' && customRepo.trim().length > 0 && !isValidRepo(customRepo));
  const intervalOptions = ['12:12 h', '24:24 h', '72:72 h (3d)', '168:168 h (7d)'].map((s) => { const [value, label] = s.split(':'); return { value, label }; });
  let repoOptions = $derived([{ value: 'official', label: t(`官方源 (${OFFICIAL_REPO})`, `Official (${OFFICIAL_REPO})`) }, { value: 'custom', label: t('自定义 Fork…', 'Custom Fork…') }]);

  function onRepoModeChange(v: string) {
    if (v === 'custom') forceCustom = true;
    else { forceCustom = false; customRepo = ''; st.cfg.update.repo = OFFICIAL_REPO; onSave(0); }
  }
  function onCustomRepoInput(e: Event) {
    const v = (e.currentTarget as HTMLInputElement).value; customRepo = v;
    if (isValidRepo(v)) { st.cfg.update.repo = v.trim(); onSave(260); }
  }
  const fmtTime = (sec?: number) => { if (!sec) return ''; try { return new Date(sec * 1000).toLocaleString(); } catch { return ''; } };
</script>

<div class="tab-head"><h2>{tr(lang, 'h_updates')}</h2><p class="tab-lead">{tr(lang, 'lead_updates')}</p></div>

<div class="t-card upd-hero">
  <div class="hero-top">
    <div class="hero-brand">
      <img class="hero-logo" src={tomoyoLogo} alt="Tomoyo" width="38" height="38" draggable="false" />
      <div><div class="hero-title"><span>Tomoyo</span><span class="t-pill">v{version}</span></div><div class="t-desc">{tr(lang, 'about_desc')}</div></div>
    </div>
    <div class="hero-acts">
      <button class="t-btn t-btn-secondary t-btn-md" onclick={() => postHost({ cmd: 'open_external', url: `https://github.com/${st.cfg.update.repo || OFFICIAL_REPO}` })}><Icon name="ExternalLink" />{tr(lang, 'btn_github')}</button>
      <button class="t-btn t-btn-primary t-btn-md" disabled={st.checkingUpdates} onclick={onCheckNow}><span class="upd-ico {st.checkingUpdates ? 'is-spinning' : ''}"><Icon name="RefreshCw" /></span>{st.checkingUpdates ? t('检查中…', 'Checking…') : tr(lang, 'btn_check_upd')}</button>
    </div>
  </div>

  {#if st.updateStatus}
    {@const us = st.updateStatus}
    <div class="status-box {st.updatePulse ? 'is-fresh' : ''}">
      {#if us.state === 'up_to_date'}
        <div class="st-ok"><Icon name="CheckCircle2" size={15} /><span>{t(`当前已是最新版本 v${us.current || version}`, `Up to date (v${us.current || version})`)}</span></div>
        {#if us.checked_at_unix}<div class="t-desc" style="margin-top:4px">{us.note ? `${us.note} · ` : ''}{t('上次检查：', 'Checked:')} {fmtTime(us.checked_at_unix)}</div>{/if}
      {:else if us.state === 'available' && us.release}
        {@const rel = us.release}
        <div class="avail-row">
          <div><div class="t-label">{t(`发现新版本 v${rel.version}`, `New release v${rel.version}`)}</div><div class="t-desc">{rel.name}</div></div>
          <div class="hero-acts">
            <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'open_external', url: rel.download_url || rel.html_url })}>{t('前往下载', 'Download')}</button>
            {#if rel.download_url}<button class="t-btn t-btn-primary t-btn-sm" disabled={!!st.installProgress && !st.installProgress.done} onclick={() => onInstall(rel)}><Icon name="Download" />{t('自动更新并重启', 'Auto-Update')}</button>{/if}
          </div>
        </div>
        {#if !rel.download_url}<div class="t-desc" style="margin-top:8px;color:var(--warn)">{t('暂无当前系统预编译包，请点前往下载查看。', 'No prebuilt asset for this OS.')}</div>{/if}
        {#if st.installProgress}
          <div class="prog-wrap">
            <div class="t-desc" style:color={st.installProgress.done && !st.installProgress.ok ? 'var(--danger)' : 'var(--text-secondary)'}>{st.installProgress.message}</div>
            <div class="prog-track"><div class="prog-fill" style:width="{Math.max(4, Math.min(100, st.installProgress.percent))}%"></div></div>
          </div>
        {/if}
        {#if rel.notes}<div class="notes-box">{rel.notes}</div>{/if}
      {:else if us.state === 'error'}
        <div class="st-err"><Icon name="AlertCircle" size={15} /><span>{us.message || 'Check failed'}</span></div>
        <div class="hero-acts" style="margin-top:10px">
          <button class="t-btn t-btn-primary t-btn-sm" onclick={onCheckNow}>{t('重试检查', 'Retry')}</button>
          <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'open_external', url: `https://github.com/${st.cfg.update.repo || OFFICIAL_REPO}/releases` })}>Releases</button>
        </div>
      {/if}
    </div>
  {/if}
</div>

<div class="t-card" style="margin-top:14px">
  <SettingRow label={tr(lang, 'lbl_upd_auto')} desc={tr(lang, 'desc_upd_auto')} checked={st.cfg.update.auto_check} ontoggle={(v) => { st.cfg.update.auto_check = v; onSave(0); }} />
  <SettingRow label={t('发现新版本时自动更新并重启', 'Auto-update & restart')} desc={t('后台校验 SHA-256 并替换重启', 'Verifies SHA-256 & restarts')} checked={!!st.cfg.update.auto_install} ontoggle={(v) => { st.cfg.update.auto_install = v; onSave(0); }} />
  <SettingRow label={tr(lang, 'lbl_upd_interval')} desc={tr(lang, 'desc_upd_interval')}>
    <Select value={String(st.cfg.update.check_interval_hours || 24)} options={intervalOptions} align="right" minWidth="124px" onchange={(v) => { st.cfg.update.check_interval_hours = Number(v) || 24; onSave(0); }} />
  </SettingRow>
  <div class="t-row col-row">
    <div class="hero-top" style="width:100%">
      <div><div class="t-label">{tr(lang, 'lbl_upd_repo')}</div><div class="t-desc">{tr(lang, 'desc_upd_repo')}</div></div>
      <Select value={repoMode} options={repoOptions} align="right" minWidth="210px" onchange={onRepoModeChange} />
    </div>
    {#if repoMode === 'custom'}
      <div style="width:280px">
        <input class="s-inp {customInvalid ? 'is-inv' : ''}" maxlength="165" value={customRepo} placeholder="owner/repo" oninput={onCustomRepoInput} />
        {#if customInvalid}<div style="font-size:12px;color:var(--danger);margin-top:4px">owner/repo</div>{/if}
      </div>
    {/if}
  </div>
</div>
