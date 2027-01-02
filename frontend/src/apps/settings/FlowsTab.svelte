<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { FLOW_SCENARIO_TEMPLATES, STEP_META, appendFlowFromTemplate } from '../../lib/flow_templates';
  import { postHost } from '../../lib/ipc';
  import { flowExample, flowEffects } from '../../lib/flowPreview';
  import { tr, type Lang } from '../../lib/i18n';
  import type { SettingsRuntimeState } from '../../lib/settingsOps';
  import type { McpProbeResult, McpServerEntry, SelectOption, SnippetEntry, WorkflowDef, WorkflowStep } from '../../lib/types';
  import HotkeyRecorder from '../../lib/ui/HotkeyRecorder.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  interface DryRunState { flow_id?: string; trace?: Array<{ index: number; kind: string; status?: string; output: string }>; effects?: string[]; }
  let {
    st = undefined, flows = [], snippets = [], mcpServers = [], dryRes = null, mcpProbe = null, probingMcp = '',
    lang, sub = 'flows', flowsPath, snippetsPath = '', mcpPath = '',
    onSaveFlows, onSaveSnippets = () => {}, onSaveMcp = () => {}, onProbeMcp = () => {}, onUpdateInputAssist = () => {},
  }: {
    st?: SettingsRuntimeState; flows?: WorkflowDef[]; snippets?: SnippetEntry[]; mcpServers?: McpServerEntry[];
    dryRes?: DryRunState | null; mcpProbe?: McpProbeResult | null; probingMcp?: string;
    lang: Lang; sub?: string; flowsPath: string; snippetsPath?: string; mcpPath?: string;
    onSaveFlows: (next: WorkflowDef[]) => void; onSaveSnippets?: (next: SnippetEntry[]) => void;
    onSaveMcp?: (next: McpServerEntry[]) => void; onProbeMcp?: (srv: McpServerEntry) => void;
    onUpdateInputAssist?: (patch: { snippet_auto_expand?: boolean; trigger_prefix?: string; linux_mouse_super_panel?: boolean }) => void;
  } = $props();

  let fls = $derived(st ? st.flows : flows);
  let snips = $derived(st ? st.snippets : snippets);
  let mcps = $derived(st ? st.mcpServers : mcpServers);
  let mProbe = $derived(st ? st.mcpProbe : mcpProbe);
  let pMcp = $derived(st ? st.probingMcp : probingMcp);
  let dr = $derived((st ? st.dryRes : dryRes) as DryRunState | null);
  let ia = $derived(st?.cfg.input_assist ?? { snippet_auto_expand: false, trigger_prefix: ';', linux_mouse_super_panel: false });

  let isEn = $derived(lang === 'en');
  const t = (zh: string, en: string) => (isEn ? en : zh);
  let hkEditId = $state<string | null>(null), dryId = $state<string | null>(null), drySample = $state('  Tomoyo\n   Shell  '), editingId = $state<string | null>(null);
  let sKw = $state(''), sTitle = $state(''), sTags = $state(''), sTpl = $state(''), sEdit = $state<string | null>(null);
  let mName = $state(''), mCmd = $state(''), mArgs = $state(''), mEnv = $state(''), mEdit = $state<string | null>(null);

  const FLOW_HK_PRESETS: SelectOption[] = ['Alt+Shift+V', 'Alt+Shift+T', 'Alt+Shift+N', 'Alt+Shift+A', 'F2', 'F3'].map((v) => ({ value: v, label: v }));
  let stepOptions = $derived<SelectOption[]>(STEP_META.map((s) => ({ value: s.value, label: isEn ? s.en : s.zh })));

  let deleteId = $state<string | null>(null);
  let draftName = $state(''), draftKeyword = $state(''), draftDesc = $state('');
  let draftSteps = $state<WorkflowStep[]>([{ kind: 'read_clipboard', value: '' }, { kind: 'single_line', value: '' }, { kind: 'copy_text', value: '' }]);

  const stepMeta = (kind: string) => STEP_META.find((s) => s.value === kind);
  const stepLabel = (kind: string) => { const m = stepMeta(kind); return m ? (isEn ? m.en : m.zh) : kind; };
  const hasTemplateFlow = (tplId: string) => { const low = tplId.toLowerCase(); return fls.some((f) => { const fid = f.id.toLowerCase(); return fid === low || fid.startsWith(`${low}_`); }); };

  function updateDraftStep(idx: number, patch: Partial<WorkflowStep>) { draftSteps = draftSteps.map((s, i) => (i === idx ? { ...s, ...patch } : s)); }
  function moveDraftStep(idx: number, delta: number) {
    const to = idx + delta;
    if (to < 0 || to >= draftSteps.length) return;
    const copy = [...draftSteps], [picked] = copy.splice(idx, 1);
    copy.splice(to, 0, picked!); draftSteps = copy;
  }
  function editFlow(f: WorkflowDef) {
    editingId = f.id; draftName = f.name; draftKeyword = f.keyword; draftDesc = f.description;
    draftSteps = f.steps.length ? f.steps.map((s) => ({ kind: s.kind, value: s.value || '' })) : [{ kind: 'read_clipboard', value: '' }];
  }
  const runDry = (f: WorkflowDef) => postHost({ cmd: 'dry_run_flow', flow: $state.snapshot(f), sample_clip: drySample });

  function createFlow() {
    const name = draftName.trim();
    if (!name || !draftSteps.length) return;
    const baseKw = (draftKeyword.trim() || name).toLowerCase().replace(/[^a-z0-9_-]/g, '');
    const id = editingId || `custom_${baseKw || 'flow'}_${Date.now().toString(36).slice(-4)}`;
    const prev = fls.find((f) => f.id === editingId);
    const nextFlow: WorkflowDef = {
      id, name, keyword: draftKeyword.trim().toLowerCase(), hotkey: prev?.hotkey || '',
      description: draftDesc.trim(), enabled: prev ? prev.enabled : true, pin_to_super_panel: !!prev?.pin_to_super_panel,
      steps: draftSteps.map((s) => ({ kind: s.kind, value: (s.value || '').trim() })),
    };
    onSaveFlows(editingId ? fls.map((f) => (f.id === editingId ? nextFlow : f)) : [...fls, nextFlow]);
    editingId = null; draftName = draftKeyword = draftDesc = '';
  }

  function saveSnippet() {
    const k = sKw.trim(), tp = sTpl.trim();
    if (!k || !tp) return;
    const row: SnippetEntry = { keyword: k, title: sTitle.trim() || k, tags: sTags.split(',').map((x) => x.trim()).filter(Boolean), template: tp };
    onSaveSnippets(sEdit ? snips.map((s) => (s.keyword === sEdit ? row : s)) : [...snips.filter((s) => s.keyword.toLowerCase() !== k.toLowerCase()), row]);
    sEdit = null; sKw = sTitle = sTags = sTpl = '';
  }

  function saveMcpServer() {
    const n = mName.trim(), c = mCmd.trim();
    if (!n || !c) return;
    let args: string[] = [];
    const at = mArgs.trim();
    if (at.startsWith('[')) { try { const p = JSON.parse(at); if (Array.isArray(p)) args = p.map(String).filter(Boolean); } catch {} }
    if (!args.length && at) args = at.split(/\s+/).filter(Boolean);
    const env: Record<string, string> = {};
    for (const part of mEnv.split(/[;\n]+/)) { const i = part.indexOf('='); if (i > 0) env[part.slice(0, i).trim()] = part.slice(i + 1).trim(); }
    const prev = mEdit ? mcps.find((s) => s.name.toLowerCase() === mEdit!.toLowerCase()) : undefined;
    const row: McpServerEntry = { name: n, command: c, args, env, enabled: prev ? prev.enabled : true };
    onSaveMcp([...mcps.filter((s) => s.name.toLowerCase() !== (mEdit || n).toLowerCase() && s.name.toLowerCase() !== n.toLowerCase()), row]);
    mEdit = null; mName = mCmd = mArgs = mEnv = '';
  }
</script>

{#snippet tomlDev(path: string, file: string, attr: string, cmd: 'open_path' | 'reveal_path' = 'open_path')}
  <details class="t-card adv-details" style="margin-top:12px" data-flows-dev={attr === 'flows' ? '' : undefined} data-snippets-dev={attr === 'snippets' ? '' : undefined} data-mcp-dev={attr === 'mcp' ? '' : undefined}>
    <summary class="adv-sum"><span class="adv-sum-left">{t('高级 / 开发者选项', 'Advanced / Developer Options')}</span></summary>
    <div class="adv-body slot-head">
      <span class="t-desc mono">{path || file}</span>
      {#if path}<button class="t-btn t-btn-secondary t-btn-sm" onclick={() => postHost({ cmd, path })}><Icon name={cmd === 'reveal_path' ? 'FolderOpen' : 'FileCode'} />{file}</button>{/if}
    </div>
  </details>
{/snippet}

{#if sub === 'mcp'}
  <div class="tab-head"><h2>{t('MCP 外部工具服务', 'MCP Tool Services')}</h2><p class="tab-lead">{t('60 秒短驻热池（连调 <15ms · 闲置自动回收 0 MB），支持一键扫描导入本机配置。', '60 s idle-reaped warm pool (<15 ms repeat calls · 0 MB idle) with local config import.')}</p></div>
  <div class="head-acts" style="margin-bottom:10px"><button class="t-btn t-btn-secondary t-btn-sm" data-discover-mcp onclick={() => postHost({ cmd: 'discover_local_mcp' })}><Icon name="Search" />{t('扫描导入本机 MCP', 'Import Local MCPs')}</button></div>
  <div class="t-card mcp-list">
    {#if !mcps.length}<div class="empty-msg">{t('暂无 MCP 服务，可在下方添加。', 'No MCP servers configured.')}</div>
    {:else}{#each mcps as s (s.name)}
      <div class="mcp-item"><div class="mcp-row {s.enabled ? '' : 'is-off'}">
        <div class="mcp-main">
          <div class="mcp-top">
            <Icon name="Zap" size={14} class="mcp-ico" /><span class="t-label">{s.name}</span>
            <span class="t-pill mono">{s.command} {(s.args || []).join(' ')}</span>
            {#if Object.keys(s.env || {}).length}<span class="t-pill">{Object.keys(s.env).length} env</span>{/if}
          </div>
          {#if mProbe && mProbe.name.toLowerCase() === s.name.toLowerCase()}
            <div class="mcp-probe {mProbe.ok ? '' : 'is-bad'}">
              <div class="mcp-phead"><Icon name={mProbe.ok ? 'CheckCircle2' : 'AlertCircle'} /><span>{mProbe.message}</span>{#if mProbe.elapsed_ms !== undefined}<span class="t-pill">{mProbe.elapsed_ms} ms</span>{/if}</div>
              {#if mProbe.tools?.length}<div class="tool-chips">{#each mProbe.tools as tl (tl.name)}<span class="t-pill mono" title={tl.description || ''}>{tl.name}</span>{/each}</div>{/if}
            </div>
          {/if}
        </div>
        <div class="mcp-ops">
          <button class="cfg-pill" disabled={pMcp === s.name} onclick={() => onProbeMcp(s)}>{pMcp === s.name ? '…' : t('测试连通', 'Probe')}</button>
          <button class="hk-pill" onclick={() => { mEdit = s.name; mName = s.name; mCmd = s.command; mArgs = (s.args || []).join(' '); mEnv = Object.entries(s.env || {}).map(([k, v]) => `${k}=${v}`).join('; '); }}>{t('编辑', 'Edit')}</button>
          <Switch checked={s.enabled} onchange={(v) => onSaveMcp(mcps.map((r) => (r.name === s.name ? { ...r, enabled: v } : r)))} />
          <button class="hk-pill" onclick={() => onSaveMcp(mcps.filter((r) => r.name !== s.name))}>×</button>
        </div>
      </div></div>
    {/each}{/if}
  </div>
  <div class="t-card mcp-form" style="margin-top:12px">
    <div class="form-title">{mEdit ? `${t('编辑：', 'Edit: ')}${mEdit}` : t('添加 MCP 工具服务', 'Add MCP Tool Server')}</div>
    <div class="form-grid"><input class="s-inp" bind:value={mName} placeholder={t('服务名 (filesystem)', 'Name (filesystem)')} style="font-family:inherit" /><input class="s-inp" bind:value={mCmd} placeholder={t('命令 (npx / uvx)', 'Command (npx / uvx)')} /></div>
    <div class="form-grid"><input class="s-inp" bind:value={mArgs} placeholder={t('参数（空格分隔）', 'Args')} /><input class="s-inp" bind:value={mEnv} placeholder={t('环境变量 KEY=VAL', 'Env KEY=VAL')} /></div>
    <div class="form-foot">
      <div>{#if mEdit}<button class="t-btn t-btn-ghost t-btn-sm" onclick={() => { mEdit = null; mName = mCmd = mArgs = mEnv = ''; }}>{t('取消', 'Cancel')}</button>{/if}</div>
      <button class="t-btn t-btn-primary t-btn-sm" disabled={!mName.trim() || !mCmd.trim()} onclick={saveMcpServer}><Icon name="Plus" />{mEdit ? t('保存修改', 'Update') : t('添加服务', 'Save')}</button>
    </div>
  </div>
  {@render tomlDev(mcpPath, 'mcp.toml', 'mcp', 'reveal_path')}
{:else if sub === 'snippets'}
  <div class="tab-head"><h2>{t('快捷短语与模板 (snip)', 'Snippets (snip)')}</h2><p class="tab-lead">{t('输入触发词快速展开常用文本、日期或剪贴板内容。', 'Expand frequent text, dates, or clipboard content.')}</p></div>
  <div class="t-card" style="margin-bottom:12px" data-input-assist-snippets>
    <div class="slot-head">
      <div><div class="t-label">{t('全局输入触发自动展开（按需）', 'Global Auto-Expand (Opt-in)')}</div><div class="t-desc">{t('默认关闭零钩子；开启后在任意输入框键入前缀加触发词自动展开。', 'Off by default (zero hooks). Expands prefix + keyword in any input box.')}</div></div>
      <Switch checked={ia.snippet_auto_expand} ariaLabel="Global snippet auto expand" onchange={(v) => onUpdateInputAssist({ snippet_auto_expand: v })} />
    </div>
    {#if ia.snippet_auto_expand}
      <div class="head-acts" style="margin-top:8px">
        <span class="t-desc">{t('触发前缀：', 'Prefix:')}</span>
        {#each [';', ':', '/', '`'] as pfx}
          <button class="hk-pill {ia.trigger_prefix === pfx ? 'is-bound' : ''}" data-ia-prefix={pfx} onclick={() => onUpdateInputAssist({ trigger_prefix: pfx })}>{pfx}</button>
        {/each}
      </div>
    {/if}
  </div>
  <div class="t-card flow-list">
    {#if !snips.length}<div class="empty-msg">{t('暂无短语，可在下方录入。', 'No snippets yet.')}</div>
    {:else}{#each snips as s}
      <div class="flow-item"><div class="flow-row">
        <div class="flow-main"><div class="flow-top"><span class="t-pill">{s.keyword}</span><span class="t-label">{s.title}</span>{#each s.tags || [] as tg}<span class="t-pill">#{tg}</span>{/each}</div><div class="t-desc mono">{s.template}</div></div>
        <div class="flow-ops"><button class="hk-pill" onclick={() => { sEdit = s.keyword; sKw = s.keyword; sTitle = s.title; sTags = (s.tags || []).join(', '); sTpl = s.template; }}>{t('编辑', 'Edit')}</button><button class="hk-pill" onclick={() => onSaveSnippets(snips.filter((x) => x.keyword !== s.keyword))}>×</button></div>
      </div></div>
    {/each}{/if}
  </div>
  <div class="t-card creator" style="margin-top:14px">
    <div class="creator-title">{sEdit ? `${t('编辑：', 'Edit: ')}${sEdit}` : t('快速录入短语', 'Add Snippet')}</div>
    <div class="creator-grid"><input class="s-inp" bind:value={sKw} placeholder={t('触发词 (sig)', 'Keyword (sig)')} style="font-family:inherit" /><input class="s-inp" bind:value={sTitle} placeholder={t('标题', 'Title')} style="font-family:inherit" /></div>
    <input class="s-inp" bind:value={sTags} placeholder={t('标签 (逗号分隔)', 'Tags (mail,work)')} style="font-family:inherit" />
    <input class="s-inp" bind:value={sTpl} placeholder={t('模板 ({{date}} / {{clipboard}})', 'Template body')} />
    <div class="chip-grid">{#each ['{{date}}', '{{datetime}}', '{{unix}}', '{{uuid}}', '{{clipboard}}'] as v}<button class="hk-pill" onclick={() => (sTpl = sTpl ? `${sTpl} ${v}` : v)}>+{v}</button>{/each}</div>
    <div class="creator-foot">
      {#if sEdit}<button class="hk-pill" onclick={() => { sEdit = null; sKw = sTitle = sTags = sTpl = ''; }}>{t('取消', 'Cancel')}</button>{:else}<span></span>{/if}
      <button class="hk-pill is-bound" disabled={!sKw.trim() || !sTpl.trim()} onclick={saveSnippet}>{sEdit ? t('保存', 'Update') : t('录入并重载', 'Add')}</button>
    </div>
  </div>
  {#if snippetsPath}{@render tomlDev(snippetsPath, 'snippets.toml', 'snippets')}{/if}
{:else}
  <div class="tab-head"><h2>{tr(lang, 'h_flows')}</h2><p class="tab-lead">{tr(lang, 'lead_flows')}</p></div>
  <div class="t-card packs-card" data-flow-templates>
    <div class="packs-head"><div><div class="t-label">{t('一键场景模板（免手工拼装）', 'One-Click Scenario Templates')}</div><div class="t-desc">{t('精选高频自动化场景，点击「一键添加」即刻写入工作流并热重载生效。', 'Add ready-to-run workflows instantly; bind a shortcut or run by keyword.')}</div></div></div>
    <div class="tpl-grid">
      {#each FLOW_SCENARIO_TEMPLATES as tpl (tpl.id)}
        {@const added = hasTemplateFlow(tpl.id)}
        <div class="pack-item" data-flow-tpl={tpl.id}>
          <div class="pack-top"><span class="pack-name">{isEn ? tpl.enName : tpl.zhName}</span><span class="t-pill {added ? 'is-ok' : ''}">{added ? t('✓ 已添加', '✓ Added') : tpl.keyword}</span></div>
          <div class="pack-desc">{isEn ? tpl.enDesc : tpl.zhDesc}</div>
          <div class="t-desc">{flowEffects(tpl.steps(isEn), isEn)}</div>
          <details class="flow-preview">
            <summary>{t('预览示例', 'Preview example')}</summary>
            {#each flowExample(tpl.id, isEn) as value, i}
              <div>{i ? t('示例结果', 'Example output') : t('输入', 'Input')}<code>{value}</code></div>
            {/each}
            <div class="t-desc">{t('仅演示，不执行、不读剪贴板', 'Example only. No access to your clipboard.')}</div>
          </details>
          <div class="tpl-foot">
            <div class="step-chain" style="margin-top:0">{#each tpl.steps(isEn) as stp, si}{#if si > 0}<span>→</span>{/if}<span class="step-chip">{stepLabel(stp.kind)}</span>{/each}</div>
            <button class="cfg-pill" disabled={fls.length >= 32} data-add-flow-tpl={tpl.id} onclick={() => { const next = appendFlowFromTemplate(tpl.id, fls, lang); if (next.length !== fls.length) onSaveFlows(next); }}><Icon name="Plus" size={11} />{t('一键添加', 'One-Click Add')}</button>
          </div>
        </div>
      {/each}
    </div>
  </div>

  <div class="t-card flow-list">
    {#if !fls.length}<div class="empty-msg">{t('暂无工作流，可在上方一键添加场景模板或在下方新建。', 'No workflows configured yet.')}</div>
    {:else}{#each fls as f, i}
      {@const editingHk = hkEditId === f.id}
      <div class="flow-item">
        <div class="flow-row {f.enabled ? '' : 'is-off'}">
          <div class="flow-main">
            <div class="flow-top">
              <Icon name="Workflow" size={14} class="flow-ico" /><span class="t-label">{f.name}</span>
              {#if f.keyword}<span class="t-pill">{f.keyword}</span>{/if}
              <button class="hk-pill {f.hotkey || editingHk ? 'is-bound' : ''}" data-flow-hk={f.id} onclick={() => (hkEditId = editingHk ? null : f.id)}><Icon name="Keyboard" size={11} /><span>{f.hotkey || t('绑定全局热键', 'Bind Hotkey')}</span></button>
            </div>
            {#if f.description}<div class="t-desc">{f.description}</div>{/if}
            {#if flowEffects(f.steps, isEn)}<div class="t-desc">{flowEffects(f.steps, isEn)}</div>{/if}
            <div class="step-chain">{#each f.steps as s, si}{#if si > 0}<span>→</span>{/if}<span class="step-chip">{stepLabel(s.kind)}</span>{/each}</div>
          </div>
          <div class="flow-ops">
            <button class="hk-pill {f.pin_to_super_panel ? 'is-bound' : ''}" onclick={() => onSaveFlows(fls.map((x, k) => (k === i ? { ...x, pin_to_super_panel: !x.pin_to_super_panel } : x)))}>⚡ {t('超级面板', 'SP')}</button>
            <button class="hk-pill" onclick={() => { dryId = dryId === f.id ? null : f.id; if (dryId === f.id) runDry(f); }}>{t('试跑', 'Dry')}</button>
            <button class="hk-pill" onclick={() => editFlow(f)}>{t('编辑', 'Edit')}</button>
            <Switch checked={f.enabled} ariaLabel={f.name} onchange={(v) => onSaveFlows(fls.map((x, k) => (k === i ? { ...x, enabled: v } : x)))} />
            <button class="t-btn t-btn-ghost t-btn-sm" aria-label={t('删除工作流', 'Delete workflow')} onclick={() => deleteId = deleteId === f.id ? null : f.id}><Icon name="Trash2" /></button>
          </div>
        </div>
        {#if deleteId === f.id}
          <div class="hk-drawer">
            <span>{t('确认删除这条工作流？', 'Delete this workflow?')}</span>
            <button class="hk-pill" onclick={() => deleteId = null}>{t('保留', 'Keep')}</button>
            <button class="hk-pill" onclick={() => { deleteId = null; onSaveFlows(fls.filter(x => x.id !== f.id)); }}>{t('删除', 'Delete')}</button>
          </div>
        {/if}
        {#if dryId === f.id}
          <div class="hk-drawer" style="flex-direction:column;align-items:stretch;gap:6px">
            <div style="display:flex;align-items:center;gap:8px">
              <input class="t-chip" style="flex:1;text-align:left;cursor:text" bind:value={drySample} placeholder={t('测试输入/剪贴板…', 'Sample clipboard…')} />
              <button class="hk-pill is-bound" onclick={() => runDry(f)}>{t('执行', 'Run')}</button>
            </div>
            {#if dr && dr.flow_id === f.id}
              <div class="t-desc mono">{#each dr.trace || [] as trc}<div>[{trc.index}] {trc.status === 'skipped' ? '⏭ ' : trc.status === 'matched' ? '✓ ' : trc.status === 'fallback' ? '🛡 ' : ''}{trc.kind} → {trc.output}</div>{/each}{#if dr.effects?.length}<div>{t('预期副作用:', 'Skipped:')} {dr.effects.join(' · ')}</div>{/if}</div>
            {/if}
          </div>
        {/if}
        {#if editingHk}
          <div class="hk-drawer" data-flow-hk-drawer={f.id}>
            <div class="t-desc">{t('按下直接静默触发（自动继承全屏/远控避让）。', 'Triggers directly (auto-avoids fullscreen apps).')}</div>
            <HotkeyRecorder {lang} value={f.hotkey || ''} presets={FLOW_HK_PRESETS} allowDisable={true} disabledLabel={t('未绑定', 'Unbound')} onchange={(spec) => onSaveFlows(fls.map((x, k) => (k === i ? { ...x, hotkey: spec.trim() } : x)))} />
          </div>
        {/if}
      </div>
    {/each}{/if}
  </div>

  <div class="t-card creator" style="margin-top:14px">
    <div class="creator-title">{t('新建动作工作流', 'Create Action Workflow')}</div>
    <div class="creator-grid"><input class="s-inp" bind:value={draftName} placeholder={t('工作流名称', 'Flow name')} style="font-family:inherit" /><input class="s-inp" bind:value={draftKeyword} placeholder={t('快捷触发词（可选）', 'Keyword (optional)')} /></div>
    <input class="s-inp" bind:value={draftDesc} placeholder={t('简要说明（可选）', 'Description (optional)')} style="font-family:inherit" />
    {#if flowEffects(draftSteps, isEn)}<div class="t-desc">{flowEffects(draftSteps, isEn)}</div>{/if}
    <div class="steps-editor">
      {#each draftSteps as step, idx}
        {@const m = stepMeta(step.kind)}
        <div class="step-edit-row">
          <span class="step-num">#{idx + 1}</span>
          <Select size="sm" minWidth="156px" value={step.kind} options={stepOptions} onchange={(k) => updateDraftStep(idx, { kind: k })} />
          {#if m?.needsVal}<div class="step-val"><input class="s-inp" value={step.value || ''} placeholder={m.ph} oninput={(e) => updateDraftStep(idx, { value: (e.currentTarget as HTMLInputElement).value })} /></div>{/if}
          {#if draftSteps.length > 1}
            <button class="hk-pill" disabled={idx === 0} onclick={() => moveDraftStep(idx, -1)}>↑</button>
            <button class="hk-pill" disabled={idx === draftSteps.length - 1} onclick={() => moveDraftStep(idx, 1)}>↓</button>
            <button class="t-btn t-btn-ghost t-btn-sm" onclick={() => { if (draftSteps.length > 1) draftSteps = draftSteps.filter((_, i) => i !== idx); }}><Icon name="Trash2" size={12} /></button>
          {/if}
        </div>
      {/each}
    </div>
    <div class="creator-foot">
      <button class="t-btn t-btn-secondary t-btn-sm" onclick={() => { if (draftSteps.length < 12) draftSteps = [...draftSteps, { kind: 'trim', value: '' }]; }}><Icon name="Plus" />{t('追加步骤', 'Add Step')}</button>
      <button class="t-btn t-btn-primary t-btn-sm btn-add-flow" disabled={!draftName.trim()} onclick={createFlow}><Icon name="Plus" />{t('保存并热重载', 'Save Workflow')}</button>
    </div>
  </div>
  {#if flowsPath}{@render tomlDev(flowsPath, 'flows.toml', 'flows')}{/if}
{/if}

<style>
  .tpl-grid .pack-desc { flex: initial; }
  .tpl-grid .tpl-foot { align-items: end; margin-top: auto; }
  .tpl-foot .step-chain { flex: 1 1 160px; }
  .tpl-foot button { margin-inline-start: auto; }
  .flow-preview { font-size: 12px; line-height: 1.5; min-width: 0; }
  .flow-preview summary { color: var(--accent); cursor: pointer; }
  .flow-preview code { display: block; padding: 4px 8px; overflow-wrap: anywhere; white-space: pre-wrap; background: var(--canvas); border-radius: 5px; }
  .flow-preview > div { margin-top: 6px; }
</style>
