<script lang="ts">
  import { CAP_TOOLS } from '../../lib/settings_search';
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import { defaultCaptureToolHotkeys, normalizeExcludedAppToken } from '../../lib/defaults';
  import { captureToolComboFromEvent, collectUnifiedPluginHotkeys, normalizeCaptureToolKey, resetPluginHotkeyOverride, setPluginHotkeyOverride } from '../../lib/hotkeys';
  import { tr, type Lang } from '../../lib/i18n';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import type { CaptureToolHotkeys, HotkeyAuditItem, HotkeySlotStatus, LiveProbeResult, SelectOption, SuspectProcess, TomoyoConfig, WorkflowDef } from '../../lib/types';
  import Combobox from '../../lib/ui/Combobox.svelte';
  import HotkeyRecorder from '../../lib/ui/HotkeyRecorder.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  let {
    st, lang, platform = '', runningApps,
    onRunAudit, onProbe, onApplyFreeKey, onToggleOverride, onUpdateAvoidance,
    onUpdateSuperPanel, onUpdateInputAssist = () => {}, onUpdatePluginConfig, onSaveFlows, onUpdateCaptureTools, onJumpFlows,
  }: {
    st: SettingsRuntimeState; lang: Lang; platform?: string; runningApps: string[];
    onRunAudit: () => void; onProbe: (spec: string) => void;
    onApplyFreeKey: (slot: 'main' | 'clipboard' | 'translate' | 'capture' | 'pin' | 'ocr' | 'record', key: string) => void;
    onToggleOverride: (v: boolean) => void;
    onUpdateAvoidance: (fullscreen: boolean, excluded: string[], localToggle?: string, taskbarRestore?: boolean) => void;
    onUpdateSuperPanel: (patch: Partial<NonNullable<TomoyoConfig['super_panel']>>) => void;
    onUpdateInputAssist?: (patch: { snippet_auto_expand?: boolean; trigger_prefix?: string; linux_mouse_super_panel?: boolean }) => void;
    onUpdatePluginConfig: (hotkeys: Record<string, string>, settings: Record<string, Record<string, string | number | boolean>>, displayModes?: Record<string, string>) => void;
    onSaveFlows: (next: WorkflowDef[]) => void;
    onUpdateCaptureTools: (next: CaptureToolHotkeys, resetPluginBag?: boolean) => void;
    onJumpFlows: () => void;
  } = $props();
  let ia = $derived(st.cfg.input_assist ?? { snippet_auto_expand: false, trigger_prefix: ';', linux_mouse_super_panel: false });

  let isLinux = $derived(platform ? platform === 'linux' : (typeof navigator !== 'undefined' && /linux/i.test(navigator.platform || navigator.userAgent)));
  let isEn = $derived(lang === 'en');
  const t = (zh: string, en: string) => (isEn ? en : zh);
  let filter = $state('all'), probeDraft = $state(''), selectedSuspect = $state<{ spec: string; suspect: SuspectProcess } | null>(null), manualDiagOpen = $state<boolean | null>(null);
  let confirmKill = $state(false), killing = $state(false);

  $effect(() => { void selectedSuspect?.suspect.pid; confirmKill = false; killing = false; });

  const toOpts = (arr: string[]): SelectOption[] => arr.map((v) => ({ value: v, label: v }));
  const MAIN_PRESETS = toOpts(['Alt+Space', 'Ctrl+Space', 'Ctrl+Shift+Space', 'Alt+Q']);
  const SP_PRESETS = toOpts(['Alt+Q', 'Alt+E', 'Ctrl+Alt+Q', 'F2']);
  const HOST_PRESETS = toOpts(['Ctrl+Alt+Space', 'Pause', 'ScrollLock', 'Alt+Shift+Space', 'F12']);
  const FLOW_PRESETS = toOpts(['Alt+Shift+V', 'Alt+Shift+T', 'Alt+Shift+N', 'Alt+Shift+A', 'F2']);
  const BASE_PLUG = ['F1', 'F3', 'Alt+S', 'Alt+C', 'Alt+V', 'Alt+T', 'Alt+N', 'Alt+O'];

  let sp = $derived(st.cfg.super_panel ?? { enabled: true, hotkey: 'Alt+Q', trigger_mode: 'right_hold', hold_ms: 320, auto_translate_selection: true, excluded_apps: [] });
  let pluginRows = $derived(collectUnifiedPluginHotkeys(st.plugins, st.cfg));
  let boundFlows = $derived(st.flows.map((f, idx) => ({ f, idx })).filter(({ f }) => !!(f.hotkey && f.hotkey.trim())));
  const plugPresets = (def: string) => toOpts((def && !BASE_PLUG.includes(def) ? [def, ...BASE_PLUG] : BASE_PLUG).slice(0, 6));

  let mainSt = $derived(st.hotkeyHealth.main);
  let mainBad = $derived(!!st.cfg.hotkey && !!mainSt && !mainSt.disabled && !mainSt.ok);
  let mainOv = $derived(!!st.cfg.hotkey && !!mainSt?.ok && !!mainSt?.overridden);
  let mainFree = $derived(st.hotkeyAudit?.recommended_free?.main || []);
  let mainSuspects = $derived((mainBad || mainOv) && st.cfg.hotkey && st.hotkeyAudit ? (st.hotkeyAudit.items.find((it) => it.spec.toLowerCase() === st.cfg.hotkey.toLowerCase())?.suspects || []) : []);

  let pluginConflicts = $derived(Object.entries(st.hotkeyHealth.plugins || {}).filter(([, s]) => s && !s.disabled && !s.ok && s.spec).map(([slot, s]) => ({ slot, st: s })));
  let conflictTotal = $derived((st.hotkeyAudit?.conflicts ?? 0) + pluginConflicts.length);
  let diagOpen = $derived(manualDiagOpen ?? (conflictTotal > 0 || !!st.probeResult));

  let filteredMatrix = $derived.by(() => {
    const list = st.hotkeyAudit?.items || [];
    if (filter === 'busy') return list.filter((i) => i.status === 'conflict' || i.status === 'occupied_external' || i.status === 'overridden');
    return filter === 'free' ? list.filter((i) => i.status === 'free') : list;
  });

  function applyCapToolKey(tool: keyof CaptureToolHotkeys, raw: string) {
    const norm = normalizeCaptureToolKey(raw);
    if (!norm) return;
    const cur = st.cfg.capture.tool_hotkeys, prev = cur[tool], next: CaptureToolHotkeys = { ...cur, [tool]: norm };
    for (const item of CAP_TOOLS) if (item.k !== tool && cur[item.k].toLowerCase() === norm.toLowerCase()) { next[item.k] = prev; break; }
    onUpdateCaptureTools(next);
  }
  function onCapKey(tool: keyof CaptureToolHotkeys, e: KeyboardEvent) {
    if (e.key === 'Tab') return;
    if (e.key === 'Escape') { (e.currentTarget as HTMLInputElement).blur(); return; }
    const combo = captureToolComboFromEvent(e);
    if (combo) { e.preventDefault(); e.stopPropagation(); applyCapToolKey(tool, combo); }
  }

  const statusLabel = (s: string) => (s === 'conflict' ? t('冲突被占', 'Conflict') : s === 'overridden' ? t('已自动接管', 'Rescued') : s === 'occupied_external' ? t('其他程序占用', 'Occupied') : s === 'tomoyo' ? t('Tomoyo 使用中', 'Tomoyo') : t('空闲可用', 'Free'));
  const fmtSlot = (s?: string | null) => (s === 'main' ? t('主启动器', 'Main Launcher') : (s || ''));
  const matrixNote = (item: HotkeyAuditItem) => (item.status === 'overridden' ? `Tomoyo (${fmtSlot(item.tomoyo_slot)}) ${t('已优先接管', 'active')}` : item.status === 'conflict' || item.status === 'occupied_external' ? t('其他程序占用 · 点右侧「查占用」定位', 'Held by another app — click Check') : item.tomoyo_slot ? `Tomoyo (${fmtSlot(item.tomoyo_slot)})` : t('空闲可绑定', 'Available'));
  const probeBadge = (p: LiveProbeResult): [string, string] => (p.is_free ? ['is-ok', t('空闲可用', 'Free')] : p.confidence === 'confirmed' ? ['is-tomoyo', t('已定位占用窗口', 'Owner Found')] : p.confidence === 'likely' ? ['is-occupied_external', t('疑似响应程序', 'Likely Holder')] : ['is-override', t('后台或系统占用', 'Background / OS Hold')]);
</script>

{#snippet hkRow(rowAttr: string, title: string, pills: Array<[string, boolean?]>, desc: string, val: string, presets: SelectOption[], status: HotkeySlotStatus | undefined, resetKey: string | undefined, onReset: (() => void) | undefined, swVal: boolean | undefined, onSw: ((v: boolean) => void) | undefined, onChg: (v: string) => void)}
  <div class="slot-row" data-setting={rowAttr} data-plugin-hk={rowAttr.includes(':') && !rowAttr.startsWith('flow:') ? rowAttr : undefined}>
    <div class="slot-head">
      <div class="slot-info">
        <div class="mod-top"><span class="t-label">{title}</span>{#each pills as pl}<span class="t-pill {pl[1] ? 'is-ok' : ''}">{pl[0]}</span>{/each}</div>
        {#if desc}<div class="t-desc">{desc}</div>{/if}
      </div>
      <div class="row-actions">
        {#if onSw !== undefined && swVal !== undefined}<Switch checked={swVal} ariaLabel={title} onchange={onSw} />{/if}
        {#if onReset && resetKey}<button class="cfg-pill" data-reset-plugin-hk={resetKey} onclick={onReset}><Icon name="RotateCcw" size={11} />{t('默认', 'Reset')}</button>{/if}
        <HotkeyRecorder {lang} value={val} {presets} allowDisable={true} {status} disabledLabel={t('未绑定', 'Unbound')} onchange={onChg} />
      </div>
    </div>
  </div>
{/snippet}

<div class="tab-head-bar">
  <div><h2>{tr(lang, 'h_hotkeys')}</h2><p class="tab-lead">{tr(lang, 'lead_hotkeys')}</p></div>
  <div class="row-actions">
    {#if isLinux}<button class="t-btn t-btn-ghost t-btn-md" data-open-wl-hk onclick={() => postHost({ cmd: 'open_wayland_shortcut_config' })}><Icon name="ExternalLink" />{t('系统快捷键', 'OS Shortcuts')}</button>{/if}
    <button class="t-btn t-btn-primary t-btn-md" disabled={st.auditingHotkeys} onclick={onRunAudit}><Icon name="RefreshCw" />{st.auditingHotkeys ? t('正在扫描…', 'Scanning…') : t('重新扫描热键', 'Scan Now')}</button>
  </div>
</div>

{#if st.hotkeyAudit}
  {@const au = st.hotkeyAudit}
  <div class="kpi-strip">
    {#each [{ l: t('已扫描', 'Scanned'), v: au.total_probed, c: '' }, { l: t('其他占用', 'External'), v: au.external_occupied, c: '' }, { l: t('已接管', 'Rescued'), v: au.overridden || 0, c: 'is-ov' }, { l: t('未解决冲突', 'Conflicts'), v: au.conflicts, c: au.conflicts > 0 ? 'is-bad' : 'is-ok' }] as k}
      <div class="kpi-pill {k.c}"><span>{k.l}</span><strong>{k.v}</strong></div>
    {/each}
  </div>
{/if}

<div class="t-card sec-card">
  <div class="sec-title"><Icon name="ShieldAlert" size={14} /><span>{t('主启动器快捷键与冲突自动接管', 'Main Launcher & Conflict Auto-Rescue')}</span></div>
  <div class="slot-row" data-setting="hk_hub">
    <div class="slot-head">
      <div class="slot-info">
        <div class="slot-top">
          <span class="t-label">{t('主启动器唤起', 'Main Launcher')}</span>
          {#if mainBad}<span class="pill is-bad"><Icon name="AlertTriangle" size={11} /> {mainSt?.reason || tr(lang, 'hk_conflict')}</span>
          {:else if mainOv}<span class="pill is-override"><Icon name="Zap" size={11} /> {t('已高优接管', 'Auto-Rescued')}</span>
          {:else if st.cfg.hotkey && mainSt?.ok}<span class="pill is-ok"><Icon name="CheckCircle2" size={11} /> {tr(lang, 'hk_ok')}</span>{/if}
        </div>
        <div class="t-desc">{t('点击右侧热键框直接按键录入，或从预设切换。', 'Click key box to press a shortcut or pick a preset.')}</div>
      </div>
      <div class="slot-ctrl"><HotkeyRecorder {lang} value={st.cfg.hotkey} presets={MAIN_PRESETS} allowDisable={false} onchange={(next) => onApplyFreeKey('main', next)} /></div>
    </div>
    {#if mainBad || mainOv}
      <div class="slot-remedy">
        <div class="remedy-meta">
          {#if mainSuspects.length}<div class="rec-line"><span class="rec-hint">{t('疑似外部占用：', 'Suspected holder:')}</span>{#each mainSuspects as sus}<button class="sus-tag" onclick={() => { manualDiagOpen = true; selectedSuspect = { spec: st.cfg.hotkey, suspect: sus }; }}>{sus.process_name} · {t('查看解除方案', 'How to fix')}</button>{/each}</div>{/if}
          {#if mainFree.length}<div class="rec-line"><span class="rec-hint">{t('实测空闲可一键换无冲突键：', 'Zero-conflict free keys:')}</span>{#each mainFree as fk}<button class="free-chip" onclick={() => onApplyFreeKey('main', fk)}>{fk}</button>{/each}</div>{/if}
        </div>
        {#if st.cfg.hotkey}
          <div class="slot-acts">
            {#if mainBad}<button class="t-btn t-btn-primary t-btn-sm btn-rescue-main" onclick={() => onToggleOverride(true)}><Icon name="Zap" size={12} />{t('一键接管', 'Rescue Now')}</button>{/if}
            <button class="t-btn t-btn-secondary t-btn-sm" disabled={!!st.probingSpec} onclick={() => onProbe(st.cfg.hotkey)}><Icon name="Crosshair" />{st.probingSpec === st.cfg.hotkey ? t('检测中…', 'Checking…') : t('查占用', 'Check Owner')}</button>
          </div>
        {/if}
      </div>
    {/if}
  </div>
  <div class="slot-row override-row">
    <div class="slot-info">
      <div class="slot-top"><Icon name="Zap" size={14} class="ov-ico" /><span class="t-label">{t('高优先级强行接管冲突热键', 'Auto High-Priority Conflict Rescue')}</span></div>
      <div class="t-desc">{t('开启时优先从冲突软件接管绑定；关闭时保留外部占用并回退或告警。', 'Claims conflicted global shortcuts cleanly when enabled; falls back when off.')}</div>
    </div>
    <Switch checked={!!st.cfg.override_conflict_hotkeys} onchange={onToggleOverride} />
  </div>
</div>

<div class="t-card sec-card" style="margin-top:14px" data-unified-hotkeys data-setting="hk_plugins">
  <div class="sec-title"><Icon name="Keyboard" size={14} /><span>{t('全局快捷键总览 · 超级面板、插件与工作流集中管理', 'All Global Shortcuts · Super Panel, Plugins & Workflows')}</span></div>
  {@render hkRow('hk_super', t('超级面板全局唤起', 'Super Panel Summon'), [[sp.enabled ? t('已启用', 'Enabled') : t('已关闭', 'Off'), sp.enabled]], t('光标旁呼出快捷动作并自动翻译选中文本。', 'Cursor quick actions & instant selection translate.'), sp.hotkey ?? 'Alt+Q', SP_PRESETS, st.hotkeyHealth.super_panel, undefined, undefined, sp.enabled, (v) => onUpdateSuperPanel({ enabled: v }), (v) => onUpdateSuperPanel({ hotkey: v }))}
  {#if isLinux && sp.enabled}
    <div class="slot-row" data-linux-mouse-sp>
      <div class="slot-head">
        <div>
          <div class="t-label">{t('Linux 鼠标长按呼出超级面板（按需 X11/XWayland 钩子）', 'Linux Mouse Hold Trigger (Opt-in X11/XWayland)')}</div>
          <div class="t-desc">{t('默认关闭零钩子；开启后长按右键或中键唤起（纯 Wayland 无 XWayland 时自动忽略）。', 'Off by default. Long-press right/middle button on X11/XWayland.')}</div>
        </div>
        <Switch checked={ia.linux_mouse_super_panel} ariaLabel="Linux mouse super panel trigger" onchange={(v) => onUpdateInputAssist({ linux_mouse_super_panel: v })} />
      </div>
      {#if ia.linux_mouse_super_panel}
        <div class="head-acts" style="margin-top:6px;flex-wrap:wrap">
          {#each [['right_hold', '右键长按', 'Right Hold'], ['middle_hold', '中键长按', 'Middle Hold']] as [val, zh, en]}
            <button class="hk-pill {sp.trigger_mode === val ? 'is-bound' : ''}" onclick={() => onUpdateSuperPanel({ trigger_mode: val })}>{isEn ? en : zh}</button>
          {/each}
          {#each [250, 320, 450] as ms}
            <button class="hk-pill {sp.hold_ms === ms ? 'is-bound' : ''}" onclick={() => onUpdateSuperPanel({ hold_ms: ms })}>{ms}ms</button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
  {@render hkRow('hk_host_toggle', t('远控时本机/远端热键切换', 'Remote / Local Host Toggle'), [], t('全屏远程桌面内一键临时切回或释放本机快捷键。', 'Flip local shortcuts back on inside fullscreen remote desktop.'), st.cfg.hotkey_local_toggle ?? 'Ctrl+Alt+Space', HOST_PRESETS, st.hotkeyHealth.local_toggle, undefined, undefined, undefined, undefined, (v) => onUpdateAvoidance(st.cfg.suspend_hotkeys_in_fullscreen !== false, st.cfg.hotkey_excluded_apps || [], v, undefined))}

  <div class="v3-section" style="margin-top:6px">{t(`已安装插件全局快捷键（${pluginRows.length} 项）`, `Plugin Global Shortcuts (${pluginRows.length})`)}</div>
  {#if !pluginRows.length}<div class="t-desc" style="padding:6px 0">{t('当前已安装插件未声明全局快捷键。', 'No installed plugins declare global shortcuts.')}</div>
  {:else}{#each pluginRows as r (r.slotKey)}
    {@render hkRow(r.slotKey, r.label, r.pluginEnabled ? [[r.pluginName]] : [[r.pluginName], [t('已停用', 'Off')]], r.defaultSpec ? `${t('默认：', 'Default: ')}${r.defaultSpec}` : '', r.activeSpec, plugPresets(r.defaultSpec), st.hotkeyHealth.plugins?.[r.slotKey], r.overridden ? r.slotKey : undefined, r.overridden ? () => onUpdatePluginConfig(resetPluginHotkeyOverride(st.cfg.plugin_hotkeys, r.pluginId, r.hotkeyId), { ...(st.cfg.plugin_settings || {}) }) : undefined, undefined, undefined, (spec) => onUpdatePluginConfig(setPluginHotkeyOverride(st.cfg.plugin_hotkeys, r.pluginId, r.hotkeyId, spec), { ...(st.cfg.plugin_settings || {}) }))}
  {/each}{/if}

  <div class="slot-row" style="padding-bottom:6px">
    <div class="slot-head">
      <span class="v3-section" style="padding:0">{t(`工作流快捷键（${boundFlows.length} 项已绑定）`, `Workflow Shortcuts (${boundFlows.length})`)}</span>
      <button class="cfg-pill" data-jump-flows onclick={onJumpFlows}>{t('管理工作流 →', 'Action Flows →')}</button>
    </div>
    {#if !boundFlows.length}<div class="t-desc">{t('暂无绑定全局热键的工作流。', 'No workflow shortcuts bound yet.')}</div>{/if}
  </div>
  {#each boundFlows as { f, idx } (f.id)}
    {@render hkRow('flow:' + f.id, f.name, [...(f.keyword ? [[f.keyword] as [string]] : []), ...(!f.enabled ? [[t('已停用', 'Off')] as [string]] : [])], '', f.hotkey || '', FLOW_PRESETS, undefined, undefined, undefined, undefined, undefined, (spec) => onSaveFlows(st.flows.map((x, i) => (i === idx ? { ...x, hotkey: spec.trim() } : x))))}
  {/each}

  <details class="adv-sub" style="margin-top:8px" data-capture-tools-drawer data-setting="hk_capture_tools">
    <summary class="adv-sum"><span class="adv-sum-left">{t('截图画布标注工具栏快捷键（14 项）', 'In-Capture Annotation Tool Keys (14 Tools)')}</span><span class="t-pill">{t('截图内生效', 'Canvas')}</span></summary>
    <div class="adv-body">
      <div class="slot-head" style="margin-bottom:8px">
        <span class="t-desc">{t('点击键位框按单键或组合键修改，重复键位自动互换。', 'Click a key box and press A–Z / 0–9 (or Shift/Ctrl/Alt + key).')}</span>
        <button class="cfg-pill" data-reset-cap-tools onclick={() => onUpdateCaptureTools(defaultCaptureToolHotkeys(), true)}><Icon name="RotateCcw" size={11} />{t('恢复默认', 'Reset')}</button>
      </div>
      <div class="cap-grid">
        {#each CAP_TOOLS as ct (ct.k)}
          <label class="cap-cell" data-setting={'canvas:' + ct.k}><span class="v2-lbl">{isEn ? ct.en : ct.zh}</span><input type="text" class="cap-inp" data-cap-tool={ct.k} value={st.cfg.capture.tool_hotkeys[ct.k]} aria-label={isEn ? ct.en : ct.zh} onkeydown={(e) => onCapKey(ct.k, e)} onchange={(e) => applyCapToolKey(ct.k, (e.currentTarget as HTMLInputElement).value)} /></label>
        {/each}
      </div>
    </div>
  </details>
</div>

<div class="t-card sec-card" style="margin-top:14px">
  <div class="avoid-row" data-setting="hk_fullscreen">
    <div><div class="t-label">{t('全屏游戏与全屏视频时自动避让热键', 'Auto-Yield Hotkeys in Fullscreen Games & Videos')}</div><div class="t-desc">{t('全屏游戏或视频播放期间自动放行快捷键，避免误触打断。', 'Yields shortcuts while fullscreen games or videos run.')}</div></div>
    <Switch checked={st.cfg.suspend_hotkeys_in_fullscreen !== false} onchange={(v) => onUpdateAvoidance(v, st.cfg.hotkey_excluded_apps || [])} />
  </div>
  <div class="avoid-row" data-setting="hk_restore" style="margin-top:10px">
    <div>
      <div class="t-label">{isLinux ? t('移出远控画面或点面板时自动切回本机热键', 'Auto-Restore Local Hotkeys Outside Remote Session') : t('点任务栏或移出远控画面时自动切回本机热键', 'Auto-Restore Local Hotkeys on Taskbar / Outside Click')}</div>
      <div class="t-desc">{isLinux ? t('远控窗口内透传给远端；点击桌面或面板自动恢复本机快捷键。', 'Forwards inside remote windows; clicking desktop/panel restores local keys.') : t('远控画面内透传给远端；点击任务栏或桌面自动恢复本机快捷键。', 'Forwards inside remote sessions; clicking taskbar/desktop restores local keys.')}</div>
    </div>
    <Switch checked={st.cfg.hotkey_yield_taskbar_restore !== false} onchange={(v) => onUpdateAvoidance(st.cfg.suspend_hotkeys_in_fullscreen !== false, st.cfg.hotkey_excluded_apps || [], undefined, v)} />
  </div>
  <div class="avoid-col" data-setting="hk_remote">
    <div><div class="t-label">{t('远程桌面与指定应用避让名单', 'Remote Desktop & App Hotkey Yield List')}</div><div class="t-desc">{t('前台命中以下应用（如 RustDesk）时，快捷键直接透传给对方。', 'Passes all shortcuts directly to focused apps below.')}</div></div>
    <Combobox selected={st.cfg.hotkey_excluded_apps || []} suggestions={runningApps} placeholder={isLinux ? t('搜索或输入进程名（如 rustdesk）…', 'Process name (e.g. rustdesk)…') : t('搜索或输入进程名（如 rustdesk.exe）…', 'App .exe (e.g. rustdesk.exe)…')} emptyText={t('尚未配置避让应用', 'No apps excluded')} normalize={(r) => normalizeExcludedAppToken(r, isLinux)} invalidMessage={isLinux ? t('请输入合法进程名', 'Invalid process name') : t('请输入合法 .exe 名', 'Invalid .exe name')} onchange={(next) => onUpdateAvoidance(st.cfg.suspend_hotkeys_in_fullscreen !== false, next)} />
  </div>
</div>

<details class="t-card adv-details" style="margin-top:14px" open={diagOpen} data-hotkey-diagnostics data-setting="hk_diag">
  <summary class="adv-sum" onclick={(e) => { e.preventDefault(); manualDiagOpen = !diagOpen; }}>
    <span class="adv-sum-left"><Icon name="ShieldAlert" size={14} /><span>{t('高级热键冲突诊断与占用矩阵', 'Advanced Hotkey Conflict Diagnostics & Occupancy Matrix')}</span></span>
    <span class="pill {conflictTotal > 0 ? 'is-bad' : 'is-ok'}">{conflictTotal > 0 ? t(`${conflictTotal} 项冲突`, `${conflictTotal} conflict(s)`) : t('无冲突', '0 conflicts')}</span>
  </summary>
  <div class="adv-body">
    {#if pluginConflicts.length}
      <div class="t-card sec-card" style="margin-bottom:12px;border-color:var(--danger)">
        <div class="t-label" style="color:var(--danger)">{t(`插件快捷键冲突（${pluginConflicts.length} 项）`, `Plugin Shortcut Conflicts (${pluginConflicts.length})`)}</div>
        {#each pluginConflicts as pc}
          <div class="t-row" style="padding:6px 0">
            <div><div class="t-label">{pc.slot} · <code>{pc.st.spec}</code></div><div class="t-desc">{pc.st.reason || t('已被其他软件占用', 'Occupied by another app')}</div></div>
            <button class="t-btn t-btn-secondary t-btn-sm" disabled={st.probingSpec === pc.st.spec} onclick={() => onProbe(pc.st.spec)}>{t('查占用', 'Check Owner')}</button>
          </div>
        {/each}
      </div>
    {/if}

    {#if st.probeResult}
      {@const pr = st.probeResult}
      {@const pb = probeBadge(pr)}
      <div class="t-card probe-card {pr.is_free ? 'is-free-hit' : pr.found ? 'is-hit' : ''}" style="margin:0 0 12px">
        <div class="probe-head">
          <div class="probe-title"><strong>{t('占用检测结果：', 'Owner Check:')}</strong><kbd class="t-kbd">{pr.spec}</kbd><span class="pill {pb[0]}">{pb[1]}</span></div>
          {#if pr.found && pr.exe_path}<button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'reveal_path', path: pr.exe_path })}><Icon name="FolderOpen" />{t('定位程序目录', 'Reveal App')}</button>{/if}
        </div>
        <div class="probe-body">
          <div>{pr.detail}</div>
          {#if pr.window_title}<div class="probe-meta">{t('响应窗口：', 'Window:')} {pr.window_title}</div>{/if}
          {#if pr.exe_path}<div class="probe-meta mono">{pr.exe_path}</div>{/if}
        </div>
      </div>
    {/if}

    <div class="mat-bar">
      <div><div class="t-label">{t('常用快捷键占用列表', 'Common System Shortcuts Status')}</div><div class="t-desc">{t('可按键或输入组合键实测被谁占用，或筛选当前空闲键。', 'Press or type any shortcut below to check owner or filter free keys.')}</div></div>
      <Segmented value={filter} options={[{ value: 'all', label: t('全部', 'All') }, { value: 'busy', label: t('已占用', 'Occupied') }, { value: 'free', label: t('空闲', 'Free') }]} onchange={(v) => (filter = v)} />
    </div>

    <div class="probe-bar">
      <HotkeyRecorder {lang} value={probeDraft} presets={MAIN_PRESETS} allowDisable={true} disabledLabel={t('按键录入待测键…', 'Press key to check…')} onchange={(v) => { probeDraft = v; if (v && !st.probingSpec) onProbe(v); }} />
      <input class="s-inp" style="flex:1" bind:value={probeDraft} placeholder={t('或手输组合键 (如 Alt+C, F1)…', 'Or type shortcut (Alt+C, F1)…')} onkeydown={(e) => e.key === 'Enter' && probeDraft.trim() && !st.probingSpec && onProbe(probeDraft.trim())} />
      <button class="t-btn t-btn-primary t-btn-sm" disabled={!probeDraft.trim() || !!st.probingSpec} onclick={() => onProbe(probeDraft.trim())}><Icon name="Crosshair" />{st.probingSpec ? t('检测中…', 'Checking…') : t('检测此键', 'Check Key')}</button>
    </div>

    {#if selectedSuspect}
      {@const sus = selectedSuspect.suspect}
      <div class="sus-card" data-suspect-detail={sus.process_name}>
        <div class="sus-head">
          <div class="sus-title">
            <Icon name="Info" size={14} class="sus-ico" /><strong>{sus.process_name}</strong><span class="sus-pid">PID {sus.pid}</span><kbd class="t-kbd">{selectedSuspect.spec}</kbd>
            <span class="sus-conf {sus.confidence === 'high' ? 'is-high' : ''}">{sus.confidence === 'high' ? t('配置文件实锤', 'Config Confirmed') : t('常见默认键参考', 'Default Key Ref')}</span>
          </div>
          <button class="sus-close" onclick={() => (selectedSuspect = null)} aria-label="Close"><Icon name="X" /></button>
        </div>
        <p class="sus-rem">{sus.remediation || t(`请在 ${sus.process_name} 设置中修改 ${selectedSuspect.spec}，再重新扫描。`, `Unbind ${selectedSuspect.spec} in ${sus.process_name} settings, then rescan.`)}</p>
        {#if sus.exe_path}<div class="sus-path">{sus.exe_path}</div>{/if}
        <div class="sus-acts">
          {#if sus.exe_path}<button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd: 'reveal_path', path: sus.exe_path })}><Icon name="FolderOpen" />{t('定位目录', 'Reveal')}</button>{/if}
          {#if sus.can_terminate}
            <button class="t-btn t-btn-{confirmKill ? 'danger' : 'secondary'} t-btn-sm" disabled={killing} onclick={() => { if (!confirmKill) confirmKill = true; else { killing = true; postHost({ cmd: 'terminate_conflict_process', pid: sus.pid, process_name: sus.process_name }); } }}>
              <Icon name="PowerOff" />{killing ? t('结束中…', 'Stopping…') : confirmKill ? t(`确认结束 ${sus.process_name}`, `Confirm Stop ${sus.process_name}`) : t('结束进程', 'Stop Process')}
            </button>
          {/if}
        </div>
      </div>
    {/if}

    {#if st.auditingHotkeys && !st.hotkeyAudit}<div class="t-skeleton" style="height:100px"></div>
    {:else}
      <div class="mat-list">
        {#each filteredMatrix as item}
          <div class="mat-row">
            <div class="mat-key"><kbd class="t-kbd">{item.spec}</kbd></div>
            <div><span class="pill is-{item.status}">{statusLabel(item.status)}</span></div>
            <div class="mat-sus">
              {#if item.suspects.length}{#each item.suspects as sus}<button class="sus-tag" onclick={() => (selectedSuspect = { spec: item.spec, suspect: sus })}>{sus.process_name} · {sus.reason}</button>{/each}
              {:else}<span class="t-desc">{matrixNote(item)}</span>{/if}
            </div>
            <div class="mat-act">
              {#if item.status === 'conflict' || item.status === 'occupied_external' || item.status === 'overridden'}
                <button class="t-btn t-btn-ghost t-btn-sm" disabled={!!st.probingSpec} onclick={() => onProbe(item.spec)}><Icon name="Crosshair" size={12} />{st.probingSpec === item.spec ? '…' : t('查占用', 'Check')}</button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</details>
