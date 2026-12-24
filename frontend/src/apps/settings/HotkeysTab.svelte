<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import { normalizeExcludedAppToken } from '../../lib/defaults';
  import { tr, type Lang } from '../../lib/i18n';
  import type {
    HotkeyAuditReport,
    HotkeyHealthReport,
    LiveProbeResult,
    SuspectProcess,
    TomoyoConfig,
  } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import Combobox from '../../lib/ui/Combobox.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Switch from '../../lib/ui/Switch.svelte';
  import HotkeyProbeBar from './HotkeyProbeBar.svelte';
  import HotkeySlotsCard from './HotkeySlotsCard.svelte';
  import SuspectDetailCard from './SuspectDetailCard.svelte';

  interface Props {
    cfg: TomoyoConfig;
    lang: Lang;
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
  }

  let {
    cfg, lang, runningApps, health, audit, auditing, probingSpec, probeResult,
    onRunAudit, onProbe, onApplyFreeKey, onToggleOverride, onUpdateAvoidance,
  }: Props = $props();

  const isLinux = typeof navigator !== 'undefined' && /linux/i.test(navigator.platform || navigator.userAgent);
  const hostTogglePresets = ['Ctrl+Alt+Space', 'Pause', 'ScrollLock', 'Alt+Shift+Space', 'F12', ''];

  function normalizeApp(raw: string): string | null {
    return normalizeExcludedAppToken(raw, isLinux);
  }

  let filter = $state('all');
  let selectedSuspect = $state<{ spec: string; suspect: SuspectProcess } | null>(null);
  let isEn = $derived(lang === 'en');

  const slotPresets = {
    main: [{ value: 'Alt+Space', label: 'Alt+Space' }, { value: 'Ctrl+Space', label: 'Ctrl+Space' }, { value: 'Ctrl+Shift+Space', label: 'Ctrl+Shift+Space' }, { value: 'Alt+Q', label: 'Alt+Q' }],
    clipboard: [{ value: 'Alt+V', label: 'Alt+V' }, { value: 'Ctrl+Shift+V', label: 'Ctrl+Shift+V' }, { value: 'Alt+`', label: 'Alt+`' }, { value: 'Ctrl+Alt+V', label: 'Ctrl+Alt+V' }],
    translate: [{ value: 'Alt+T', label: 'Alt+T' }, { value: 'Ctrl+Shift+T', label: 'Ctrl+Shift+T' }, { value: 'Alt+Q', label: 'Alt+Q' }, { value: 'F4', label: 'F4' }],
    capture: [{ value: 'F1', label: 'F1' }, { value: 'Alt+S', label: 'Alt+S' }, { value: 'Alt+A', label: 'Alt+A' }, { value: 'Ctrl+Shift+A', label: 'Ctrl+Shift+A' }, { value: 'PrintScreen', label: 'PrintScreen' }],
    pin: [{ value: 'F3', label: 'F3' }, { value: 'Alt+3', label: 'Alt+3' }, { value: 'Alt+P', label: 'Alt+P' }, { value: 'Ctrl+Shift+P', label: 'Ctrl+Shift+P' }],
    ocr: [{ value: 'Alt+Shift+C', label: 'Alt+Shift+C' }, { value: 'Ctrl+Shift+O', label: 'Ctrl+Shift+O' }, { value: 'F4', label: 'F4' }, { value: 'Alt+O', label: 'Alt+O' }],
    record: [{ value: 'Alt+Shift+R', label: 'Alt+Shift+R' }, { value: 'Ctrl+Shift+R', label: 'Ctrl+Shift+R' }, { value: 'Alt+R', label: 'Alt+R' }, { value: 'F9', label: 'F9' }],
  };

  let slots = $derived([
    { id: 'main' as const, label: isEn ? 'Main Launcher' : '主启动器唤起', spec: cfg.hotkey, st: health.main, on: true, presets: slotPresets.main },
  ]);

  let pluginConflicts = $derived(
    Object.entries(health.plugins || {})
      .filter(([, st]) => st && !st.disabled && !st.ok && st.spec)
      .map(([slot, st]) => ({ slot, st })),
  );

  let filteredMatrix = $derived.by(() => {
    const list = audit?.items || [];
    if (filter === 'busy') return list.filter((i) => i.status === 'conflict' || i.status === 'occupied_external' || i.status === 'overridden');
    if (filter === 'free') return list.filter((i) => i.status === 'free');
    return list;
  });

  function statusLabel(st: string): string {
    if (isEn) {
      if (st === 'conflict') return 'Conflict';
      if (st === 'overridden') return 'Rescued';
      if (st === 'occupied_external') return 'Occupied';
      if (st === 'tomoyo') return 'Tomoyo';
      return 'Free';
    }
    if (st === 'conflict') return '冲突被占';
    if (st === 'overridden') return '已强行接管';
    if (st === 'occupied_external') return '外部占用';
    if (st === 'tomoyo') return 'Tomoyo 已占';
    return '当前空闲';
  }

  function formatTomoyoSlot(slot: string): string {
    if (slot === 'main') return isEn ? 'Main Launcher' : '主启动器唤起';
    return slot;
  }
</script>

<div class="tab-head-bar">
  <div>
    <h2>{tr(lang, 'h_hotkeys')}</h2>
    <p class="tab-lead">{tr(lang, 'lead_hotkeys')}</p>
  </div>
  <Button variant="primary" disabled={auditing} onclick={onRunAudit}>
    <Icon name="RefreshCw" size={13} />
    {auditing ? (isEn ? 'Scanning…' : '正在探测…') : (isEn ? 'Scan Now' : '重新扫描热键')}
  </Button>
</div>

{#if audit}
  <div class="kpi-strip">
    <div class="kpi-pill"><span>{isEn ? 'Probed' : '已扫描'}</span><strong>{audit.total_probed}</strong></div>
    <div class="kpi-pill"><span>{isEn ? 'External' : '外部占用'}</span><strong>{audit.external_occupied}</strong></div>
    <div class="kpi-pill is-ov"><span>{isEn ? 'Rescued' : '高优接管'}</span><strong>{audit.overridden || 0}</strong></div>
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
  onSelectSuspect={(spec, suspect) => (selectedSuspect = { spec, suspect })}
/>

{#if pluginConflicts.length > 0}
  <div class="t-card sec-card" style="margin-top:14px;border-color:color-mix(in srgb, var(--err, #ef4444) 45%, var(--border))">
    <div class="t-label" style="color:var(--err, #ef4444)">
      {isEn ? `Plugin Global Hotkey Conflicts (${pluginConflicts.length})` : `插件全局热键冲突（${pluginConflicts.length} 项）`}
    </div>
    {#each pluginConflicts as pc}
      <div class="t-row" style="padding:6px 0;border-bottom:1px solid var(--border)">
        <div>
          <div class="t-label">{pc.slot} · <code>{pc.st.spec}</code></div>
          <div class="t-desc">{pc.st.reason || (isEn ? 'Shortcut occupied by another app' : '快捷键已被其他软件占用')}</div>
        </div>
        <Button variant="secondary" size="sm" disabled={probingSpec === pc.st.spec} onclick={() => onProbe(pc.st.spec)}>
          {isEn ? 'Probe Owner' : '探测占用'}
        </Button>
      </div>
    {/each}
  </div>
{/if}

<!-- Fullscreen & Remote-Desktop Zero-Polling Hotkey Avoidance -->
<div class="t-card sec-card" style="margin-top:14px">
  <div class="avoid-row">
    <div>
      <div class="t-label">{isEn ? 'Auto-Yield Hotkeys in Fullscreen Games / Videos' : '全屏游戏与全屏视频时自动避让热键'}</div>
      <div class="t-desc">
        {isEn
          ? 'Zero-polling check only on keypress; passes keys straight through during D3D or borderless fullscreen.'
          : '零后台轮询，仅在按键瞬间放行全屏游戏/播放器，杜绝误呼出打断。'}
      </div>
    </div>
    <Switch
      checked={cfg.suspend_hotkeys_in_fullscreen !== false}
      onchange={(v) => onUpdateAvoidance(v, cfg.hotkey_excluded_apps || [])}
    />
  </div>
  <div class="avoid-row" style="margin-top:10px">
    <div>
      <div class="t-label">{isEn ? 'Auto-Restore Host Hotkeys on Taskbar / Outside Click' : '点任务栏 / 移出远控画布自动切回本机热键'}</div>
      <div class="t-desc">
        {isEn
          ? 'Keep remote hotkeys active inside the remote session canvas; clicking taskbar/desktop or dwelling on the dock temporarily restores local hotkeys.'
          : '在远控画面内操作时透传远端；点任务栏/桌面或停靠底栏时自动切回本机（如 F1 直接截远控画面）。'}
      </div>
    </div>
    <Switch
      checked={cfg.hotkey_yield_taskbar_restore !== false}
      onchange={(v) => onUpdateAvoidance(cfg.suspend_hotkeys_in_fullscreen !== false, cfg.hotkey_excluded_apps || [], undefined, v)}
    />
  </div>
  <div class="avoid-row" style="margin-top:10px">
    <div>
      <div class="t-label">{isEn ? 'Host Toggle Key (Non-Yieldable)' : '远控时一键切换本机/远端热键'}</div>
      <div class="t-desc">
        {isEn
          ? 'Always stays active on the host so you can flip back to local hotkeys even inside fullscreen remote desktop.'
          : '永不让权，全屏远控挡住任务栏时也可一键切回本机热键（再按一次或切窗后自动还原）。'}
      </div>
    </div>
    <select
      aria-label={isEn ? 'Host toggle hotkey' : '远控本机切换键'}
      value={cfg.hotkey_local_toggle ?? 'Ctrl+Alt+Space'}
      style="padding:5px 10px;border-radius:8px;border:1px solid var(--border);background:var(--card-bg, transparent);color:var(--fg);font-size:12.5px"
      onchange={(e) => onUpdateAvoidance(cfg.suspend_hotkeys_in_fullscreen !== false, cfg.hotkey_excluded_apps || [], (e.currentTarget as HTMLSelectElement).value, undefined)}
    >
      {#each hostTogglePresets as preset}
        <option value={preset}>{preset || (isEn ? 'Disabled' : '禁用')}</option>
      {/each}
      {#if cfg.hotkey_local_toggle && !hostTogglePresets.includes(cfg.hotkey_local_toggle)}
        <option value={cfg.hotkey_local_toggle}>{cfg.hotkey_local_toggle}</option>
      {/if}
    </select>
  </div>
  <div class="avoid-col">
    <div>
      <div class="t-label">{isEn ? 'Remote Desktop & App Hotkey Yield List' : '远程桌面与指定前台应用避让名单'}</div>
      <div class="t-desc">
        {isEn
          ? 'When any process below is active, Tomoyo yields all shortcuts & override hooks directly to it.'
          : '当前台窗口命中以下进程（如 RustDesk 会话 / 远程桌面）时，热键与接管钩子全部直接透传给对方。'}
      </div>
    </div>
    <Combobox
      selected={cfg.hotkey_excluded_apps || []}
      suggestions={runningApps}
      placeholder={isLinux
        ? (isEn ? 'Search running apps or type process name (e.g. rustdesk)…' : '搜索运行中程序或输入进程名（如 rustdesk）…')
        : (isEn ? 'Search running apps or type .exe (e.g. raylink.exe)…' : '搜索运行中程序或输入进程名（如 raylink.exe）…')}
      emptyText={isEn ? 'No apps excluded' : '尚未配置热键避让应用'}
      normalize={normalizeApp}
      invalidMessage={isLinux
        ? (isEn ? 'Enter a valid process name' : '请输入合法的进程名')
        : (isEn ? 'Enter a valid .exe filename' : '请输入合法的 .exe 进程名')}
      onchange={(next) => onUpdateAvoidance(cfg.suspend_hotkeys_in_fullscreen !== false, next)}
    />
  </div>
</div>

{#if probeResult}
  <div class="t-card probe-card {probeResult.is_free ? 'is-free-hit' : probeResult.found ? 'is-hit' : ''}">
    <div class="probe-head">
      <div class="probe-title">
        <strong>{isEn ? 'Differential Probe:' : '差分「抓现行」结果：'}</strong>
        <kbd class="t-kbd">{probeResult.spec}</kbd>
        {#if probeResult.is_free}
          <span class="pill is-ok">{isEn ? 'Verified Free' : '实测空闲'}</span>
        {:else if probeResult.confidence === 'confirmed'}
          <span class="pill is-tomoyo">{isEn ? 'Confirmed Owner' : '实锤窗口捕获'}</span>
        {:else if probeResult.confidence === 'likely'}
          <span class="pill is-occupied_external">{isEn ? 'CPU Spike Suspect' : '基线差分唤醒嫌疑'}</span>
        {:else}
          <span class="pill is-override">{isEn ? 'Silent / Driver Hold' : '静默底层占位'}</span>
        {/if}
      </div>
      {#if probeResult.found && probeResult.exe_path}
        <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'reveal_path', path: probeResult.exe_path })}>
          <Icon name="FolderOpen" size={13} />
          {isEn ? 'Locate Exe' : '定位程序目录'}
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

<div class="t-card sec-card" style="margin-top:14px">
  <div class="mat-bar">
    <div>
      <div class="t-label">{isEn ? 'System Shortcut Occupancy Matrix' : '系统高频热键全景占用矩阵'}</div>
      <div class="t-desc">
        {isEn
          ? 'Side-effect-free Win32 probe + 3-stage baseline-calibrated culprit finder (filters out live wallpapers & OS daemons).'
          : '零副作用扫描 + 三阶段基线校准抓现行（自动过滤动态壁纸与系统服务噪音）。'}
      </div>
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
    <div class="t-skeleton" style="height:120px"></div>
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
                  title={isEn ? 'Click to view remediation & process actions' : '点击查看解除冲突指引、定位程序或结束进程'}
                  onclick={() => (selectedSuspect = { spec: item.spec, suspect: sus })}
                >
                  {sus.process_name} · {sus.reason}
                </button>
              {/each}
            {:else if item.status === 'overridden'}
              <span class="t-desc">{isEn ? `Tomoyo (${formatTomoyoSlot(item.tomoyo_slot || '')}) rescued over silent external hold` : `Tomoyo (${formatTomoyoSlot(item.tomoyo_slot || '')}) 已自动高优接管 · 可点右侧「探测」追踪外部占位`}</span>
            {:else if item.status === 'conflict' || item.status === 'occupied_external'}
              <span class="t-desc">{isEn ? 'Silent external hold — click Probe' : '外部程序占用 · 可点右侧「探测」抓现行'}</span>
            {:else if item.tomoyo_slot}
              <span class="t-desc">Tomoyo ({formatTomoyoSlot(item.tomoyo_slot)})</span>
            {:else}
              <span class="t-desc">{isEn ? 'Available for binding' : '空闲，可直接绑定'}</span>
            {/if}
          </div>
          <div class="mat-act">
            {#if item.status === 'conflict' || item.status === 'occupied_external' || item.status === 'overridden'}
              <Button variant="ghost" size="sm" disabled={!!probingSpec} onclick={() => onProbe(item.spec)}>
                <Icon name="Crosshair" size={12} />
                {probingSpec === item.spec ? '…' : (isEn ? 'Probe' : '探测')}
              </Button>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>

