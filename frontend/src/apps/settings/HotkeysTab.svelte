<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import { normalizeExcludedAppToken } from '../../lib/defaults';
  import { tr, type Lang } from '../../lib/i18n';
  import type {
    CaptureToolHotkeys,
    HotkeyAuditReport,
    HotkeyHealthReport,
    LiveProbeResult,
    PluginEntry,
    SuspectProcess,
    TomoyoConfig,
    WorkflowDef,
  } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import Combobox from '../../lib/ui/Combobox.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Switch from '../../lib/ui/Switch.svelte';
  import HotkeyProbeBar from './HotkeyProbeBar.svelte';
  import HotkeySlotsCard from './HotkeySlotsCard.svelte';
  import SuspectDetailCard from './SuspectDetailCard.svelte';
  import UnifiedHotkeysCard from './UnifiedHotkeysCard.svelte';

  interface Props {
    cfg: TomoyoConfig;
    lang: Lang;
    platform?: string;
    plugins?: PluginEntry[];
    flows?: WorkflowDef[];
    runningApps: string[];
    health: HotkeyHealthReport;
    audit: HotkeyAuditReport | null;
    auditing: boolean;
    probingSpec: string;
    probeResult: LiveProbeResult | null;
    onRunAudit: () => void;
    onProbe: (spec: string) => void;
    onApplyFreeKey: (slot: 'main' | 'clipboard' | 'translate' | 'capture' | 'pin' | 'ocr' | 'record', key: string) => void;
    onToggleOverride: (v: boolean) => void;
    onUpdateAvoidance: (fullscreen: boolean, excluded: string[], localToggle?: string, taskbarRestore?: boolean) => void;
    onUpdateSuperPanel?: (patch: Partial<NonNullable<TomoyoConfig['super_panel']>>) => void;
    onUpdatePluginConfig?: (
      hotkeys: Record<string, string>,
      settings: Record<string, Record<string, string | number | boolean>>,
      displayModes?: Record<string, string>,
    ) => void;
    onSaveFlows?: (next: WorkflowDef[]) => void;
    onUpdateCaptureTools?: (next: CaptureToolHotkeys, resetPluginBag?: boolean) => void;
    onJumpFlows?: () => void;
  }

  let {
    cfg, lang, platform = '', plugins = [], flows = [], runningApps, health, audit, auditing, probingSpec, probeResult,
    onRunAudit, onProbe, onApplyFreeKey, onToggleOverride, onUpdateAvoidance,
    onUpdateSuperPanel = () => {}, onUpdatePluginConfig = () => {}, onSaveFlows = () => {},
    onUpdateCaptureTools = () => {}, onJumpFlows = () => {},
  }: Props = $props();

  let isLinux = $derived(
    platform ? platform === 'linux' : (typeof navigator !== 'undefined' && /linux/i.test(navigator.platform || navigator.userAgent)),
  );
  let isEn = $derived(lang === 'en');
  let filter = $state('all');
  let selectedSuspect = $state<{ spec: string; suspect: SuspectProcess } | null>(null);

  function normalizeApp(raw: string): string | null {
    return normalizeExcludedAppToken(raw, isLinux);
  }

  const mainPresets = ['Alt+Space', 'Ctrl+Space', 'Ctrl+Shift+Space', 'Alt+Q'].map((v) => ({ value: v, label: v }));

  let slots = $derived([
    { id: 'main' as const, label: isEn ? 'Main Launcher' : '主启动器唤起', spec: cfg.hotkey, st: health.main, on: true, presets: mainPresets },
  ]);

  let pluginConflicts = $derived(
    Object.entries(health.plugins || {})
      .filter(([, st]) => st && !st.disabled && !st.ok && st.spec)
      .map(([slot, st]) => ({ slot, st })),
  );

  let hasAutoOpenConflicts = $derived((audit?.conflicts ?? 0) > 0 || pluginConflicts.length > 0);
  let manualDiagOpen = $state<boolean | null>(null);
  let diagOpen = $derived(manualDiagOpen ?? (hasAutoOpenConflicts || !!probeResult));

  let filteredMatrix = $derived.by(() => {
    const list = audit?.items || [];
    if (filter === 'busy') return list.filter((i) => i.status === 'conflict' || i.status === 'occupied_external' || i.status === 'overridden');
    if (filter === 'free') return list.filter((i) => i.status === 'free');
    return list;
  });

  function statusLabel(st: string): string {
    if (isEn) {
      return st === 'conflict' ? 'Conflict' : st === 'overridden' ? 'Rescued' : st === 'occupied_external' ? 'Occupied' : st === 'tomoyo' ? 'Tomoyo' : 'Free';
    }
    return st === 'conflict' ? '冲突被占' : st === 'overridden' ? '已自动接管' : st === 'occupied_external' ? '其他程序占用' : st === 'tomoyo' ? 'Tomoyo 使用中' : '空闲可用';
  }

  function formatTomoyoSlot(slot: string): string {
    return slot === 'main' ? (isEn ? 'Main Launcher' : '主启动器') : slot;
  }
</script>

<div class="tab-head-bar">
  <div>
    <h2>{tr(lang, 'h_hotkeys')}</h2>
    <p class="tab-lead">{tr(lang, 'lead_hotkeys')}</p>
  </div>
  <Button variant="primary" disabled={auditing} onclick={onRunAudit}>
    <Icon name="RefreshCw" size={13} />
    {auditing ? (isEn ? 'Scanning…' : '正在扫描…') : (isEn ? 'Scan Now' : '重新扫描热键')}
  </Button>
</div>

{#if audit}
  <div class="kpi-strip">
    <div class="kpi-pill"><span>{isEn ? 'Scanned' : '已扫描'}</span><strong>{audit.total_probed}</strong></div>
    <div class="kpi-pill"><span>{isEn ? 'External' : '其他占用'}</span><strong>{audit.external_occupied}</strong></div>
    <div class="kpi-pill is-ov"><span>{isEn ? 'Rescued' : '已接管'}</span><strong>{audit.overridden || 0}</strong></div>
    <div class="kpi-pill {audit.conflicts > 0 ? 'is-bad' : 'is-ok'}">
      <span>{isEn ? 'Conflicts' : '未解决冲突'}</span><strong>{audit.conflicts}</strong>
    </div>
  </div>
{/if}

<HotkeySlotsCard
  {cfg}
  {lang}
  {slots}
  {audit}
  {probingSpec}
  {onApplyFreeKey}
  {onProbe}
  {onToggleOverride}
  onSelectSuspect={(spec, suspect) => { manualDiagOpen = true; selectedSuspect = { spec, suspect }; }}
/>

<UnifiedHotkeysCard
  {cfg}
  {lang}
  {plugins}
  {flows}
  {health}
  {onUpdateSuperPanel}
  onUpdateHostToggle={(v) => onUpdateAvoidance(cfg.suspend_hotkeys_in_fullscreen !== false, cfg.hotkey_excluded_apps || [], v, undefined)}
  {onUpdatePluginConfig}
  {onSaveFlows}
  {onUpdateCaptureTools}
  {onJumpFlows}
/>

<!-- Fullscreen & Remote-Desktop Hotkey Avoidance -->
<div class="t-card sec-card" style="margin-top:14px">
  {#each [
    [
      isEn ? 'Auto-Yield Hotkeys in Fullscreen Games & Videos' : '全屏游戏与全屏视频时自动避让热键',
      isEn ? 'Checks on keypress and yields shortcuts while fullscreen games or videos run.' : '全屏游戏或视频播放期间自动放行快捷键，避免误触打断。',
      cfg.suspend_hotkeys_in_fullscreen !== false,
      (v: boolean) => onUpdateAvoidance(v, cfg.hotkey_excluded_apps || []),
    ],
    [
      isLinux
        ? (isEn ? 'Auto-Restore Local Hotkeys Outside Remote Session' : '移出远控画面或点面板时自动切回本机热键')
        : (isEn ? 'Auto-Restore Local Hotkeys on Taskbar / Outside Click' : '点任务栏或移出远控画面时自动切回本机热键'),
      isLinux
        ? (isEn ? 'Forwards shortcuts inside remote windows; clicking desktop/panel restores local keys.' : '远控窗口内透传给远端；点击桌面或面板自动恢复本机快捷键。')
        : (isEn ? 'Forwards shortcuts inside remote sessions; clicking taskbar/desktop restores local keys.' : '远控画面内透传给远端；点击任务栏或桌面自动恢复本机快捷键。'),
      cfg.hotkey_yield_taskbar_restore !== false,
      (v: boolean) => onUpdateAvoidance(cfg.suspend_hotkeys_in_fullscreen !== false, cfg.hotkey_excluded_apps || [], undefined, v),
    ],
  ] as [lbl, dsc, chk, fn], i}
    <div class="avoid-row" style={i ? 'margin-top:10px' : undefined}>
      <div><div class="t-label">{lbl}</div><div class="t-desc">{dsc}</div></div>
      <Switch checked={chk as boolean} onchange={fn as (v: boolean) => void} />
    </div>
  {/each}
  <div class="avoid-col">
    <div>
      <div class="t-label">{isEn ? 'Remote Desktop & App Hotkey Yield List' : '远程桌面与指定应用避让名单'}</div>
      <div class="t-desc">{isEn ? 'Passes all shortcuts directly to focused apps below.' : '前台命中以下应用（如 RustDesk）时，快捷键直接透传给对方。'}</div>
    </div>
    <Combobox
      selected={cfg.hotkey_excluded_apps || []}
      suggestions={runningApps}
      placeholder={isLinux
        ? (isEn ? 'Search or type process name (e.g. rustdesk)…' : '搜索或输入进程名（如 rustdesk）…')
        : (isEn ? 'Search or type .exe (e.g. rustdesk.exe)…' : '搜索或输入进程名（如 rustdesk.exe）…')}
      emptyText={isEn ? 'No apps excluded' : '尚未配置避让应用'}
      normalize={normalizeApp}
      invalidMessage={isLinux ? (isEn ? 'Invalid process name' : '请输入合法进程名') : (isEn ? 'Invalid .exe name' : '请输入合法 .exe 名')}
      onchange={(next) => onUpdateAvoidance(cfg.suspend_hotkeys_in_fullscreen !== false, next)}
    />
  </div>
</div>

<!-- Progressive Disclosure: Advanced Hotkey Conflict Diagnostics & Occupancy Matrix -->
<details class="t-card adv-details" style="margin-top:14px" open={diagOpen} data-hotkey-diagnostics>
  <summary class="adv-sum" onclick={(e) => { e.preventDefault(); manualDiagOpen = !diagOpen; }}>
    <span class="adv-sum-left">
      <Icon name="ShieldAlert" size={14} />
      <span>{isEn ? 'Advanced Hotkey Conflict Diagnostics & Occupancy Matrix' : '高级热键冲突诊断与占用矩阵'}</span>
    </span>
    {#if hasAutoOpenConflicts}
      <span class="pill is-bad">{isEn ? `${(audit?.conflicts ?? 0) + pluginConflicts.length} conflict(s)` : `${(audit?.conflicts ?? 0) + pluginConflicts.length} 项冲突`}</span>
    {:else}
      <span class="pill is-ok">{isEn ? '0 conflicts' : '无冲突'}</span>
    {/if}
  </summary>
  <div class="adv-body">
    {#if pluginConflicts.length > 0}
      <div class="t-card sec-card" style="margin-bottom:12px;border-color:color-mix(in srgb, var(--danger) 40%, var(--border))">
        <div class="t-label" style="color:var(--danger)">
          {isEn ? `Plugin Shortcut Conflicts (${pluginConflicts.length})` : `插件快捷键冲突（${pluginConflicts.length} 项）`}
        </div>
        {#each pluginConflicts as pc}
          <div class="t-row" style="padding:6px 0">
            <div>
              <div class="t-label">{pc.slot} · <code>{pc.st.spec}</code></div>
              <div class="t-desc">{pc.st.reason || (isEn ? 'Occupied by another app' : '已被其他软件占用')}</div>
            </div>
            <Button variant="secondary" size="sm" disabled={probingSpec === pc.st.spec} onclick={() => onProbe(pc.st.spec)}>
              {isEn ? 'Check Owner' : '查占用'}
            </Button>
          </div>
        {/each}
      </div>
    {/if}

    {#if probeResult}
      <div class="t-card probe-card {probeResult.is_free ? 'is-free-hit' : probeResult.found ? 'is-hit' : ''}" style="margin:0 0 12px">
        <div class="probe-head">
          <div class="probe-title">
            <strong>{isEn ? 'Owner Check:' : '占用检测结果：'}</strong>
            <kbd class="t-kbd">{probeResult.spec}</kbd>
            {#if probeResult.is_free}
              <span class="pill is-ok">{isEn ? 'Free' : '空闲可用'}</span>
            {:else if probeResult.confidence === 'confirmed'}
              <span class="pill is-tomoyo">{isEn ? 'Owner Found' : '已定位占用窗口'}</span>
            {:else if probeResult.confidence === 'likely'}
              <span class="pill is-occupied_external">{isEn ? 'Likely Holder' : '疑似响应程序'}</span>
            {:else}
              <span class="pill is-override">{isEn ? 'Background / OS Hold' : '后台或系统占用'}</span>
            {/if}
          </div>
          {#if probeResult.found && probeResult.exe_path}
            <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'reveal_path', path: probeResult.exe_path })}>
              <Icon name="FolderOpen" size={13} />
              {isEn ? 'Reveal App' : '定位程序目录'}
            </Button>
          {/if}
        </div>
        <div class="probe-body">
          <div>{probeResult.detail}</div>
          {#if probeResult.window_title}
            <div class="probe-meta">{isEn ? 'Window:' : '响应窗口：'} {probeResult.window_title}</div>
          {/if}
          {#if probeResult.exe_path}
            <div class="probe-meta mono">{probeResult.exe_path}</div>
          {/if}
        </div>
      </div>
    {/if}

    <div class="mat-bar">
      <div>
        <div class="t-label">{isEn ? 'Common System Shortcuts Status' : '常用快捷键占用列表'}</div>
        <div class="t-desc">{isEn ? 'Test any shortcut below or browse available free keys.' : '可按键实测某个快捷键被谁占用，或筛选当前空闲组合键。'}</div>
      </div>
      <Segmented
        value={filter}
        options={[
          { value: 'all', label: isEn ? 'All' : '全部' },
          { value: 'busy', label: isEn ? 'Occupied' : '已占用' },
          { value: 'free', label: isEn ? 'Free' : '空闲' },
        ]}
        onchange={(v) => (filter = v)}
      />
    </div>

    <HotkeyProbeBar {lang} {probingSpec} {onProbe} />

    {#if selectedSuspect}
      <SuspectDetailCard
        spec={selectedSuspect.spec}
        suspect={selectedSuspect.suspect}
        {isEn}
        onClose={() => (selectedSuspect = null)}
      />
    {/if}

    {#if auditing && !audit}
      <div class="t-skeleton" style="height:100px"></div>
    {:else}
      <div class="mat-list">
        {#each filteredMatrix as item}
          <div class="mat-row">
            <div class="mat-key"><kbd class="t-kbd">{item.spec}</kbd></div>
            <div><span class="pill is-{item.status}">{statusLabel(item.status)}</span></div>
            <div class="mat-sus">
              {#if item.suspects.length > 0}
                {#each item.suspects as sus}
                  <button
                    type="button"
                    class="sus-tag"
                    onclick={() => (selectedSuspect = { spec: item.spec, suspect: sus })}
                  >
                    {sus.process_name} · {sus.reason}
                  </button>
                {/each}
              {:else if item.status === 'overridden'}
                <span class="t-desc">{isEn ? `Tomoyo (${formatTomoyoSlot(item.tomoyo_slot || '')}) active` : `Tomoyo (${formatTomoyoSlot(item.tomoyo_slot || '')}) 已优先接管`}</span>
              {:else if item.status === 'conflict' || item.status === 'occupied_external'}
                <span class="t-desc">{isEn ? 'Held by another app — click Check' : '其他程序占用 · 可点右侧「查占用」定位'}</span>
              {:else if item.tomoyo_slot}
                <span class="t-desc">Tomoyo ({formatTomoyoSlot(item.tomoyo_slot)})</span>
              {:else}
                <span class="t-desc">{isEn ? 'Available' : '空闲可绑定'}</span>
              {/if}
            </div>
            <div class="mat-act">
              {#if item.status === 'conflict' || item.status === 'occupied_external' || item.status === 'overridden'}
                <Button variant="ghost" size="sm" disabled={!!probingSpec} onclick={() => onProbe(item.spec)}>
                  <Icon name="Crosshair" size={12} />
                  {probingSpec === item.spec ? '…' : (isEn ? 'Check' : '查占用')}
                </Button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</details>
