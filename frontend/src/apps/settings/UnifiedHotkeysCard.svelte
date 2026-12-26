<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { defaultCaptureToolHotkeys } from '../../lib/defaults';
  import {
    captureToolComboFromEvent,
    collectUnifiedPluginHotkeys,
    normalizeCaptureToolKey,
    resetPluginHotkeyOverride,
    setPluginHotkeyOverride,
  } from '../../lib/hotkeys';
  import type { Lang } from '../../lib/i18n';
  import type {
    CaptureToolHotkeys,
    HotkeyHealthReport,
    HotkeySlotStatus,
    PluginEntry,
    SelectOption,
    TomoyoConfig,
    WorkflowDef,
  } from '../../lib/types';
  import HotkeyRecorder from '../../lib/ui/HotkeyRecorder.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  interface Props {
    cfg: TomoyoConfig;
    lang: Lang;
    plugins: PluginEntry[];
    flows: WorkflowDef[];
    health: HotkeyHealthReport;
    onUpdateSuperPanel: (patch: Partial<NonNullable<TomoyoConfig['super_panel']>>) => void;
    onUpdateHostToggle: (spec: string) => void;
    onUpdatePluginConfig: (
      hotkeys: Record<string, string>,
      settings: Record<string, Record<string, string | number | boolean>>,
      displayModes?: Record<string, string>,
    ) => void;
    onSaveFlows: (next: WorkflowDef[]) => void;
    onUpdateCaptureTools: (next: CaptureToolHotkeys, resetPluginBag?: boolean) => void;
    onJumpFlows: () => void;
  }

  let {
    cfg, lang, plugins, flows, health,
    onUpdateSuperPanel, onUpdateHostToggle, onUpdatePluginConfig,
    onSaveFlows, onUpdateCaptureTools, onJumpFlows,
  }: Props = $props();

  let isEn = $derived(lang === 'en');
  let sp = $derived(
    cfg.super_panel ?? {
      enabled: true, hotkey: 'Alt+Q', trigger_mode: 'right_hold',
      hold_ms: 320, auto_translate_selection: true, excluded_apps: [],
    },
  );

  const toOpts = (arr: string[]): SelectOption[] => arr.map((v) => ({ value: v, label: v }));
  const SP_PRESETS = toOpts(['Alt+Q', 'Alt+E', 'Ctrl+Alt+Q', 'F2']);
  const HOST_PRESETS = toOpts(['Ctrl+Alt+Space', 'Pause', 'ScrollLock', 'Alt+Shift+Space', 'F12']);
  const FLOW_PRESETS = toOpts(['Alt+Shift+V', 'Alt+Shift+T', 'Alt+Shift+N', 'Alt+Shift+A', 'F2']);
  const BASE_PLUG = ['F1', 'F3', 'Alt+S', 'Alt+C', 'Alt+V', 'Alt+T', 'Alt+N', 'Alt+O'];
  const CAP_TOOLS = 'rect:矩形:Rect|ellipse:椭圆:Ellipse|arrow:箭头:Arrow|pen:画笔:Pen|highlighter:荧光笔:Highlight|mosaic:马赛克:Mosaic|step:序号:Step|text:文字:Text|scroll:长截图:Scroll|pin:贴图:Pin|ocr:识字:OCR|ocr_copy:取字复制:Copy OCR|translate:翻译:Translate|record:录屏:Record'
    .split('|')
    .map((s) => s.split(':') as [keyof CaptureToolHotkeys, string, string]);

  let pluginRows = $derived(collectUnifiedPluginHotkeys(plugins, cfg));
  let boundFlows = $derived(flows.map((f, idx) => ({ f, idx })).filter(({ f }) => !!(f.hotkey && f.hotkey.trim())));

  function plugPresets(def: string): SelectOption[] {
    return toOpts((def && !BASE_PLUG.includes(def) ? [def, ...BASE_PLUG] : BASE_PLUG).slice(0, 6));
  }

  function applyCapToolKey(tool: keyof CaptureToolHotkeys, raw: string) {
    const norm = normalizeCaptureToolKey(raw);
    if (!norm) return;
    const cur = cfg.capture.tool_hotkeys, prev = cur[tool], next: CaptureToolHotkeys = { ...cur, [tool]: norm };
    for (const [k] of CAP_TOOLS) {
      if (k !== tool && cur[k].toLowerCase() === norm.toLowerCase()) { next[k] = prev; break; }
    }
    onUpdateCaptureTools(next);
  }

  function onCapKey(tool: keyof CaptureToolHotkeys, e: KeyboardEvent) {
    if (e.key === 'Tab') return;
    if (e.key === 'Escape') { (e.currentTarget as HTMLInputElement).blur(); return; }
    const combo = captureToolComboFromEvent(e);
    if (combo) { e.preventDefault(); e.stopPropagation(); applyCapToolKey(tool, combo); }
  }
</script>

{#snippet hkRow(rowAttr: string | undefined, title: string, pills: Array<[string, boolean?]>, desc: string, val: string, presets: SelectOption[], status: HotkeySlotStatus | undefined, resetKey: string | undefined, onReset: (() => void) | undefined, swVal: boolean | undefined, onSw: ((v: boolean) => void) | undefined, onChg: (v: string) => void)}
  <div class="slot-row" data-plugin-hk={rowAttr}>
    <div class="slot-head">
      <div class="slot-info">
        <div class="mod-top">
          <span class="t-label">{title}</span>
          {#each pills as [txt, ok]}<span class="t-pill {ok ? 'is-ok' : ''}">{txt}</span>{/each}
        </div>
        {#if desc}<div class="t-desc">{desc}</div>{/if}
      </div>
      <div class="row-actions">
        {#if onSw !== undefined && swVal !== undefined}
          <Switch checked={swVal} ariaLabel={title} onchange={onSw} />
        {/if}
        {#if onReset && resetKey}
          <button type="button" class="cfg-pill" data-reset-plugin-hk={resetKey} onclick={onReset}>
            <Icon name="RotateCcw" size={11} />{isEn ? 'Reset' : '默认'}
          </button>
        {/if}
        <HotkeyRecorder {lang} value={val} {presets} allowDisable={true} {status} disabledLabel={isEn ? 'Unbound' : '未绑定'} onchange={onChg} />
      </div>
    </div>
  </div>
{/snippet}

<div class="t-card sec-card" style="margin-top:14px" data-unified-hotkeys>
  <div class="sec-title">
    <Icon name="Keyboard" size={14} />
    <span>{isEn ? 'All Global Shortcuts · Super Panel, Plugins & Workflows' : '全局快捷键总览 · 超级面板、插件与工作流集中管理'}</span>
  </div>

  {@render hkRow(
    undefined,
    isEn ? 'Super Panel Summon' : '超级面板全局唤起',
    [[sp.enabled ? (isEn ? 'Enabled' : '已启用') : (isEn ? 'Off' : '已关闭'), sp.enabled]],
    isEn ? 'Cursor quick actions & instant selection translate.' : '光标旁呼出快捷动作并自动翻译选中文本。',
    sp.hotkey ?? 'Alt+Q', SP_PRESETS, undefined, undefined, undefined,
    sp.enabled, (v) => onUpdateSuperPanel({ enabled: v }), (v) => onUpdateSuperPanel({ hotkey: v }),
  )}

  {@render hkRow(
    undefined,
    isEn ? 'Remote / Local Host Toggle' : '远控时本机/远端热键切换',
    [],
    isEn ? 'Flip local shortcuts back on inside fullscreen remote desktop.' : '全屏远程桌面内一键临时切回或释放本机快捷键。',
    cfg.hotkey_local_toggle ?? 'Ctrl+Alt+Space', HOST_PRESETS, undefined, undefined, undefined,
    undefined, undefined, onUpdateHostToggle,
  )}

  <div class="v3-section" style="margin-top:6px">{isEn ? `Plugin Global Shortcuts (${pluginRows.length})` : `已安装插件全局快捷键（${pluginRows.length} 项）`}</div>
  {#if pluginRows.length === 0}
    <div class="t-desc" style="padding:6px 0">{isEn ? 'No installed plugins declare global shortcuts.' : '当前已安装插件未声明全局快捷键。'}</div>
  {:else}
    {#each pluginRows as r (r.slotKey)}
      {@render hkRow(
        r.slotKey, r.label,
        r.pluginEnabled ? [[r.pluginName]] : [[r.pluginName], [isEn ? 'Off' : '已停用']],
        r.defaultSpec ? (isEn ? `Default: ${r.defaultSpec}` : `默认：${r.defaultSpec}`) : '',
        r.activeSpec, plugPresets(r.defaultSpec), health.plugins?.[r.slotKey],
        r.overridden ? r.slotKey : undefined,
        r.overridden ? () => onUpdatePluginConfig(resetPluginHotkeyOverride(cfg.plugin_hotkeys, r.pluginId, r.hotkeyId), { ...(cfg.plugin_settings || {}) }) : undefined,
        undefined, undefined,
        (spec) => onUpdatePluginConfig(setPluginHotkeyOverride(cfg.plugin_hotkeys, r.pluginId, r.hotkeyId, spec), { ...(cfg.plugin_settings || {}) }),
      )}
    {/each}
  {/if}

  <div class="slot-row" style="padding-bottom:6px">
    <div class="slot-head">
      <span class="v3-section" style="padding:0">{isEn ? `Workflow Shortcuts (${boundFlows.length})` : `工作流快捷键（${boundFlows.length} 项已绑定）`}</span>
      <button type="button" class="cfg-pill" data-jump-flows onclick={onJumpFlows}>{isEn ? 'Action Flows →' : '管理工作流 →'}</button>
    </div>
    {#if boundFlows.length === 0}
      <div class="t-desc">{isEn ? 'No workflow shortcuts bound yet.' : '暂无绑定全局热键的工作流。'}</div>
    {/if}
  </div>
  {#each boundFlows as { f, idx } (f.id)}
    {@render hkRow(
      undefined, f.name,
      [...(f.keyword ? [[f.keyword] as [string]] : []), ...(!f.enabled ? [[isEn ? 'Off' : '已停用'] as [string]] : [])],
      '', f.hotkey || '', FLOW_PRESETS, undefined, undefined, undefined, undefined, undefined,
      (spec) => onSaveFlows(flows.map((x, i) => (i === idx ? { ...x, hotkey: spec.trim() } : x))),
    )}
  {/each}

  <details class="adv-sub" style="margin-top:8px" data-capture-tools-drawer>
    <summary class="adv-sum">
      <span class="adv-sum-left">{isEn ? 'In-Capture Annotation Tool Keys (14 Tools)' : '截图画布标注工具栏快捷键（14 项）'}</span>
      <span class="t-pill">{isEn ? 'Canvas' : '截图内生效'}</span>
    </summary>
    <div class="adv-body">
      <div class="slot-head" style="margin-bottom:8px">
        <span class="t-desc">{isEn ? 'Click a key box and press A–Z / 0–9 (or Shift/Ctrl/Alt + key).' : '点击键位框按单键或组合键修改，重复键位自动互换。'}</span>
        <button type="button" class="cfg-pill" data-reset-cap-tools onclick={() => onUpdateCaptureTools(defaultCaptureToolHotkeys(), true)}>
          <Icon name="RotateCcw" size={11} />{isEn ? 'Reset' : '恢复默认'}
        </button>
      </div>
      <div class="cap-grid">
        {#each CAP_TOOLS as [k, zh, en] (k)}
          <label class="cap-cell">
            <span class="v2-lbl">{isEn ? en : zh}</span>
            <input type="text" class="cap-inp" data-cap-tool={k} value={cfg.capture.tool_hotkeys[k]} aria-label={isEn ? en : zh} onkeydown={(e) => onCapKey(k, e)} onchange={(e) => applyCapToolKey(k, (e.currentTarget as HTMLInputElement).value)} />
          </label>
        {/each}
      </div>
    </div>
  </details>
</div>
