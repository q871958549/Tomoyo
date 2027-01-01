<script lang="ts">
  import { postHost } from '../../lib/ipc';
  import type { Lang } from '../../lib/i18n';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import Icon from '../../lib/ui/Icon.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  let { st, lang, platform = '' }: { st: SettingsRuntimeState; lang: Lang; platform?: string } = $props();
  let isEn = $derived(lang === 'en');
  const t = (zh: string, en: string) => (isEn ? en : zh);
  let langs = $derived(platform === 'windows' ? ['ps1', 'py'] : ['sh', 'py']);
  let draftName = $state('');
  let draftLang = $state('');
  let activeLang = $derived(langs.includes(draftLang) ? draftLang : langs[0]!);

  function createScript() {
    const clean = draftName.trim();
    if (!clean) return;
    postHost({ cmd: 'create_script_command', name: clean, lang: activeLang });
    draftName = '';
  }
</script>

<div class="tab-head">
  <h2>{t('本地脚本命令管家', 'Script Commands')}</h2>
  <p class="tab-lead">{t('零常驻、单文件脚本扩展。启用即用，调用时按需短命执行。', 'Zero-daemon single-file scripts executed only on demand.')}</p>
</div>

<div class="t-card packs-card" data-script-presets>
  <div class="packs-head">
    <div>
      <div class="t-label">{t('官方精选脚本库（免命令行）', 'Curated Script Presets')}</div>
      <div class="t-desc">{t('零第三方依赖，点击即可写入本地目录并热重载生效。', 'Zero external dependencies. One click installs and reloads.')}</div>
    </div>
  </div>
  <div class="tpl-grid">
    {#each st.scriptPresets as p (p.id)}
      <div class="pack-item" data-script-preset={p.id}>
        <div class="pack-top">
          <span class="pack-name">{isEn ? p.en_title : p.zh_title}</span>
          <span class="t-pill {p.installed ? 'is-ok' : ''}">{p.badge} · {p.keyword}</span>
        </div>
        <div class="pack-desc">{isEn ? p.en_desc : p.zh_desc}</div>
        <div class="tpl-foot">
          <span class="t-desc mono">{p.file_name}</span>
          <button
            class="cfg-pill"
            data-install-preset={p.id}
            onclick={() => postHost({ cmd: 'install_script_preset', preset_id: p.id })}
          >
            <Icon name={p.installed ? 'CheckCircle2' : 'Plus'} size={11} />
            {p.installed ? t('重装/启用', 'Reinstall') : t('一键启用', 'Enable')}
          </button>
        </div>
      </div>
    {/each}
  </div>
</div>

<div class="t-card flow-list" style="margin-top:12px" data-script-list>
  <div class="head-bar" style="padding:4px 0 8px">
    <span class="t-label">{t('已装本地脚本', 'Local Scripts')} ({st.scripts.length})</span>
    <div class="head-acts">
      <button class="hk-pill" data-refresh-scripts onclick={() => postHost({ cmd: 'refresh_script_commands' })}>{t('刷新', 'Refresh')}</button>
      {#if st.scriptsDir}
        <button class="hk-pill" onclick={() => postHost({ cmd: 'open_path', path: st.scriptsDir })}>{t('打开目录', 'Open Folder')}</button>
      {/if}
    </div>
  </div>
  {#if !st.scripts.length}
    <div class="empty-msg">{t('暂无本地脚本，可在上方一键启用精选脚本或在下方新建。', 'No local scripts yet. Enable a preset above or create one below.')}</div>
  {:else}
    {#each st.scripts as s (s.file_name)}
      <div class="flow-item" data-script-row={s.file_name}>
        <div class="flow-row {s.enabled ? '' : 'is-off'}">
          <div class="flow-main">
            <div class="flow-top">
              <span class="t-pill">{s.badge}</span>
              <span class="t-label">{s.title}</span>
              {#if s.keyword}<span class="t-pill mono">{s.keyword}</span>{/if}
              {#if !s.valid}<span class="t-pill" style="color:var(--danger)">{t('头校验异常', 'Invalid')}</span>{/if}
            </div>
            <div class="t-desc">{s.valid ? (s.description || s.file_name) : s.error}</div>
          </div>
          <div class="flow-ops">
            <button
              class="hk-pill {s.super_panel ? 'is-bound' : ''}"
              data-pin-script-sp={s.file_name}
              disabled={!s.valid}
              onclick={() => postHost({ cmd: 'toggle_script_super_panel', file_name: s.file_name, pin: !s.super_panel })}
            >⚡ {t('超级面板', 'SP')}</button>
            <button class="hk-pill" onclick={() => postHost({ cmd: 'open_path', path: s.path })}>{t('编辑', 'Edit')}</button>
            <Switch
              checked={s.enabled}
              ariaLabel={s.title}
              onchange={(v) => postHost({ cmd: 'toggle_script_command', file_name: s.file_name, enabled: v })}
            />
            <button
              class="hk-pill"
              aria-label={t('删除脚本', 'Delete script')}
              onclick={() => postHost({ cmd: 'delete_script_command', file_name: s.file_name })}
            >×</button>
          </div>
        </div>
      </div>
    {/each}
  {/if}
</div>

<div class="t-card creator" style="margin-top:12px" data-script-creator>
  <div class="creator-title">{t('新建本地脚本', 'New Script Command')}</div>
  <div class="creator-grid">
    <input class="s-inp" data-new-script-name bind:value={draftName} placeholder={t('脚本名（如 check-vpn）', 'Script name (e.g. check-vpn)')} style="font-family:inherit" />
    <div class="head-acts">
      {#each langs as code}
        <button class="hk-pill {activeLang === code ? 'is-bound' : ''}" data-script-lang={code} onclick={() => (draftLang = code)}>.{code}</button>
      {/each}
    </div>
  </div>
  <div class="creator-foot">
    <span class="t-desc mono">{st.scriptsDir || 'scripts/'}</span>
    <button class="t-btn t-btn-primary t-btn-sm" data-create-script disabled={!draftName.trim()} onclick={createScript}>
      <Icon name="Plus" />{t('新建脚本', 'Create Script')}
    </button>
  </div>
</div>
