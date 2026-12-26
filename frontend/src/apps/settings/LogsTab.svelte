<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import { tr, type Lang } from '../../lib/i18n';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  let { st, lang, onRefresh }: { st: SettingsRuntimeState; lang: Lang; onRefresh: () => void } = $props();

  let srcOptions = $derived(
    'tomoyo.log:log_main|webview.log:log_wv|update.log:log_upd|inno_setup.log:log_inno|last_crash.txt:log_crash'
      .split('|').map((s) => { const [value, k] = s.split(':'); return { value, label: tr(lang, k) }; }),
  );
</script>

<div class="tab-head-bar">
  <div><h2>{tr(lang, 'h_logs')}</h2><p class="tab-lead">{tr(lang, 'lead_logs')}</p></div>
  <div class="head-acts">
    <button class="t-btn t-btn-secondary t-btn-md" onclick={() => postHost({ cmd: 'open_logs_dir' })}><Icon name="FolderOpen" size={14} />{tr(lang, 'btn_open_logs')}</button>
    <button class="t-btn t-btn-primary t-btn-md" onclick={() => postHost({ cmd: 'copy_diagnostic_bundle' })}><Icon name="Copy" size={14} />{tr(lang, 'btn_copy_diag')}</button>
  </div>
</div>

<div class="t-card log-card">
  <div class="log-toolbar">
    <Segmented value={st.logSource} options={srcOptions} onchange={(s) => { st.logSource = s; onRefresh(); }} />
    <div class="log-right">
      <span class="chk-lbl">{tr(lang, 'log_err_only')}</span>
      <Switch checked={st.logErrorsOnly} onchange={(v) => { st.logErrorsOnly = v; onRefresh(); }} />
      <button class="t-btn t-btn-secondary t-btn-sm" onclick={onRefresh}><Icon name="RefreshCw" />{tr(lang, 'btn_refresh_logs')}</button>
      <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'clear_diagnostic_logs', source: st.logSource, errors_only: st.logErrorsOnly })}>{tr(lang, 'btn_clear_logs')}</button>
    </div>
  </div>
  <div class="t-desc" style="margin:10px 0 8px">{st.logMeta}</div>
  <pre class="log-pre">{st.logContent || '(空)'}</pre>
</div>
