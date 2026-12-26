<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import { tr, type Lang } from '../../lib/i18n';
  import type { McpProbeResult, McpServerEntry, SelectOption, SnippetEntry, WorkflowDef, WorkflowStep } from '../../lib/types';
  import McpServersCard from './McpServersCard.svelte';
  import Button from '../../lib/ui/Button.svelte';
  import HotkeyRecorder from '../../lib/ui/HotkeyRecorder.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  interface DryRunState { flow_id?: string; trace?: Array<{ index: number; kind: string; output: string }>; effects?: string[]; }
  interface Props { lang: Lang; sub?: string; flows: WorkflowDef[]; flowsPath: string; snippets?: SnippetEntry[]; snippetsPath?: string; dryRes?: DryRunState | null; mcpServers?: McpServerEntry[]; mcpPath?: string; probingMcp?: string; mcpProbe?: McpProbeResult | null; onSaveFlows: (next: WorkflowDef[]) => void; onSaveSnippets?: (next: SnippetEntry[]) => void; onSaveMcp?: (next: McpServerEntry[]) => void; onProbeMcp?: (srv: McpServerEntry) => void; }

  let { lang, sub = 'flows', flows, flowsPath, snippets = [], snippetsPath = '', dryRes = null, mcpServers = [], mcpPath = '', probingMcp = '', mcpProbe = null, onSaveFlows, onSaveSnippets, onSaveMcp, onProbeMcp }: Props = $props();
  let isEn = $derived(lang === 'en');
  let hkEditId = $state<string | null>(null), dryId = $state<string | null>(null), drySample = $state('  Tomoyo\n   Shell  '), editingId = $state<string | null>(null);
  let sKw = $state(''), sTitle = $state(''), sTags = $state(''), sTpl = $state(''), sEdit = $state<string | null>(null);

  const FLOW_HK_PRESETS: SelectOption[] = ['Alt+Shift+V', 'Alt+Shift+T', 'Alt+Shift+N', 'Alt+Shift+A', 'F2', 'F3'].map((v) => ({ value: v, label: v }));

  const STEP_META = `read_clipboard|读取剪贴板|Read Clipboard|
capture_region|区域截图|Capture Region|
capture_ocr|截图并 OCR|Capture & OCR|
capture_translate|截图并翻译|Capture & Translate|
trim|首尾去空白|Trim Whitespace|
single_line|合并为单行|Merge Single Line|
trim_lines|去除多余空行|Strip Blank Lines|
uppercase|转为大写|Uppercase|
lowercase|转为小写|Lowercase|
url_encode|URL 编码|URL Encode|
template|模板拼装|Template|例如 [{{date}}] {{text}}
llm_transform|本地/AI 文本处理|Local / AI Transform|系统提示词
copy_text|复制到剪贴板|Copy to Clipboard|
paste_text|直贴回原窗口|Paste to Window|
launch_translate|多源翻译|Launch Translate|
save_note|存为本地备忘|Save Local Note|备忘标题（可选）
open_url|打开网页|Open URL|https://example.com/?q={{text}}
fill_query|预填启动器指令|Fill Launcher Query|note + 摘录 :: {{text}}
window_layout|窗口布局预设|Window Layout|left / right / center / max
if_contains|条件：含关键词|If Contains|error / panic / warn
fallback|空值/失败兜底|Fallback|兜底文本 ({{input}})
toast|底部提示|Show Toast|完成提示语`.split('\n').map((r) => {
    const [value, zh, en, ph] = r.split('|');
    return { value, zh, en, needsVal: !!ph, ph: ph || '' };
  });

  let stepOptions = $derived<SelectOption[]>(
    STEP_META.map((s) => ({ value: s.value, label: isEn ? s.en : s.zh }))
  );

  let draftName = $state('');
  let draftKeyword = $state('');
  let draftDesc = $state('');
  let draftSteps = $state<WorkflowStep[]>([
    { kind: 'read_clipboard', value: '' },
    { kind: 'single_line', value: '' },
    { kind: 'copy_text', value: '' },
  ]);

  function stepLabel(kind: string): string {
    const m = STEP_META.find((s) => s.value === kind);
    return m ? (isEn ? m.en : m.zh) : kind;
  }

  function stepNeedsValue(kind: string): { needs: boolean; ph: string } {
    const m = STEP_META.find((s) => s.value === kind);
    return { needs: !!m?.needsVal, ph: m?.ph || '' };
  }

  function toggleEnabled(idx: number, val: boolean) {
    const next = flows.map((f, i) => (i === idx ? { ...f, enabled: val } : f));
    onSaveFlows(next);
  }

  function updateFlowHotkey(idx: number, spec: string) {
    const next = flows.map((f, i) => (i === idx ? { ...f, hotkey: spec.trim() } : f));
    onSaveFlows(next);
  }

  function togglePinSuperPanel(idx: number) {
    const next = flows.map((f, i) => (i === idx ? { ...f, pin_to_super_panel: !f.pin_to_super_panel } : f));
    onSaveFlows(next);
  }

  function removeFlow(idx: number) {
    const next = flows.filter((_, i) => i !== idx);
    onSaveFlows(next);
  }

  function addDraftStep() {
    if (draftSteps.length >= 12) return;
    draftSteps = [...draftSteps, { kind: 'trim', value: '' }];
  }

  function updateDraftStep(idx: number, patch: Partial<WorkflowStep>) {
    draftSteps = draftSteps.map((s, i) => (i === idx ? { ...s, ...patch } : s));
  }

  function moveDraftStep(idx: number, delta: number) {
    const to = idx + delta;
    if (to < 0 || to >= draftSteps.length) return;
    const copy = [...draftSteps];
    const [picked] = copy.splice(idx, 1);
    copy.splice(to, 0, picked!);
    draftSteps = copy;
  }

  function removeDraftStep(idx: number) {
    if (draftSteps.length <= 1) return;
    draftSteps = draftSteps.filter((_, i) => i !== idx);
  }

  function editFlow(f: WorkflowDef) {
    editingId = f.id;
    draftName = f.name; draftKeyword = f.keyword; draftDesc = f.description;
    draftSteps = f.steps.length ? f.steps.map((s) => ({ kind: s.kind, value: s.value || '' })) : [{ kind: 'read_clipboard', value: '' }];
  }

  function runDry(f: WorkflowDef) {
    postHost({ cmd: 'dry_run_flow', flow: $state.snapshot(f), sample_clip: drySample });
  }

  function createFlow() {
    const name = draftName.trim();
    if (!name || draftSteps.length === 0) return;
    const baseKw = (draftKeyword.trim() || name).toLowerCase().replace(/[^a-z0-9_-]/g, '');
    const id = editingId || `custom_${baseKw || 'flow'}_${Date.now().toString(36).slice(-4)}`;
    const prev = flows.find((f) => f.id === editingId);
    const nextFlow: WorkflowDef = {
      id, name, keyword: draftKeyword.trim().toLowerCase(), hotkey: prev?.hotkey || '',
      description: draftDesc.trim(), enabled: prev ? prev.enabled : true, pin_to_super_panel: !!prev?.pin_to_super_panel,
      steps: draftSteps.map((s) => ({ kind: s.kind, value: (s.value || '').trim() })),
    };
    onSaveFlows(editingId ? flows.map((f) => (f.id === editingId ? nextFlow : f)) : [...flows, nextFlow]);
    editingId = null; draftName = ''; draftKeyword = ''; draftDesc = '';
  }
  function saveSnippet() {
    const k = sKw.trim(), t = sTpl.trim();
    if (!k || !t || !onSaveSnippets) return;
    const row: SnippetEntry = { keyword: k, title: sTitle.trim() || k, tags: sTags.split(',').map((x) => x.trim()).filter(Boolean), template: t };
    onSaveSnippets(sEdit ? snippets.map((s) => (s.keyword === sEdit ? row : s)) : [...snippets.filter((s) => s.keyword.toLowerCase() !== k.toLowerCase()), row]);
    sEdit = null; sKw = ''; sTitle = ''; sTags = ''; sTpl = '';
  }
</script>

{#snippet tomlDev(path: string, file: string, attr: string)}
  {#if path}
    <details class="t-card adv-details" style="margin-top:12px" data-flows-dev={attr === 'flows' ? '' : undefined} data-snippets-dev={attr === 'snippets' ? '' : undefined}>
      <summary class="adv-sum"><span class="adv-sum-left">{isEn ? 'Advanced / Developer Options' : '高级 / 开发者选项'}</span></summary>
      <div class="adv-body slot-head">
        <span class="t-desc mono">{path}</span>
        <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'open_path', path })}><Icon name="FileCode" size={13} />{file}</Button>
      </div>
    </details>
  {/if}
{/snippet}

{#if sub === 'mcp'}
  <McpServersCard {lang} servers={mcpServers} {mcpPath} probingName={probingMcp} probeResult={mcpProbe} onSaveServers={(n) => onSaveMcp?.(n)} onProbeServer={(s) => onProbeMcp?.(s)} />
{:else if sub === 'snippets'}
  <div class="tab-head">
    <h2>{isEn ? 'Snippets (snip)' : '快捷短语与模板 (snip)'}</h2>
    <p class="tab-lead">{isEn ? 'Type a trigger keyword to expand frequent text, dates, or clipboard content.' : '输入触发词快速展开常用文本、当前日期或剪贴板内容。'}</p>
  </div>
  <div class="t-card flow-list">
    {#if snippets.length === 0}<div class="empty-msg">{isEn ? 'No snippets yet.' : '暂无短语，可在下方录入。'}</div>
    {:else}{#each snippets as s}
      <div class="flow-item"><div class="flow-row">
        <div class="flow-main"><div class="flow-top"><span class="t-pill">{s.keyword}</span><span class="t-label">{s.title}</span>{#each s.tags || [] as tg}<span class="t-pill">#{tg}</span>{/each}</div><div class="t-desc mono">{s.template}</div></div>
        <div class="flow-ops"><button type="button" class="hk-pill" onclick={() => { sEdit = s.keyword; sKw = s.keyword; sTitle = s.title; sTags = (s.tags || []).join(', '); sTpl = s.template; }}>{isEn ? 'Edit' : '编辑'}</button><button type="button" class="hk-pill" onclick={() => onSaveSnippets?.(snippets.filter((x) => x.keyword !== s.keyword))}>×</button></div>
      </div></div>
    {/each}{/if}
  </div>
  <div class="t-card creator" style="margin-top:14px">
    <div class="creator-title">{sEdit ? (isEn ? `Edit: ${sEdit}` : `编辑：${sEdit}`) : (isEn ? 'Add Snippet' : '快速录入短语')}</div>
    <div class="creator-grid">
      <Input size="sm" bind:value={sKw} placeholder={isEn ? 'Keyword (sig)' : '触发词 (sig)'} />
      <Input size="sm" bind:value={sTitle} placeholder={isEn ? 'Title' : '标题'} />
    </div>
    <Input size="sm" bind:value={sTags} placeholder={isEn ? 'Tags (mail,work)' : '标签 (逗号分隔)'} />
    <Input size="sm" mono bind:value={sTpl} placeholder={isEn ? 'Template body' : '模板 ({{date}} / {{clipboard}})'} />
    <div class="chip-grid">{#each ['{{date}}', '{{datetime}}', '{{unix}}', '{{uuid}}', '{{clipboard}}'] as v}<button type="button" class="hk-pill" onclick={() => (sTpl = sTpl ? `${sTpl} ${v}` : v)}>+{v}</button>{/each}</div>
    <div class="creator-foot">
      {#if sEdit}<button type="button" class="hk-pill" onclick={() => { sEdit = null; sKw = ''; sTitle = ''; sTags = ''; sTpl = ''; }}>{isEn ? 'Cancel' : '取消'}</button>{:else}<span></span>{/if}
      <button type="button" class="hk-pill is-bound" disabled={!sKw.trim() || !sTpl.trim()} onclick={saveSnippet}>{sEdit ? (isEn ? 'Update' : '保存') : (isEn ? 'Add' : '录入并重载')}</button>
    </div>
  </div>
  {@render tomlDev(snippetsPath, 'snippets.toml', 'snippets')}
{:else}
<div class="tab-head">
  <h2>{tr(lang, 'h_flows')}</h2>
  <p class="tab-lead">{tr(lang, 'lead_flows')}</p>
</div>

<div class="t-card flow-list">
  {#if flows.length === 0}
    <div class="empty-msg">{isEn ? 'No workflows configured yet.' : '暂无工作流，可在下方创建自定义动作管道。'}</div>
  {:else}
    {#each flows as f, i}
      {@const editingHk = hkEditId === f.id}
      <div class="flow-item">
        <div class="flow-row {f.enabled ? '' : 'is-off'}">
          <div class="flow-main">
            <div class="flow-top">
              <Icon name="Workflow" size={14} class="flow-ico" />
              <span class="t-label">{f.name}</span>
              {#if f.keyword}<span class="t-pill">{f.keyword}</span>{/if}
              <button
                type="button"
                class="hk-pill {f.hotkey || editingHk ? 'is-bound' : ''}"
                data-flow-hk={f.id}
                onclick={() => (hkEditId = editingHk ? null : f.id)}
              >
                <Icon name="Keyboard" size={11} />
                <span>{f.hotkey || (isEn ? 'Bind Hotkey' : '绑定全局热键')}</span>
              </button>
            </div>
            {#if f.description}<div class="t-desc">{f.description}</div>{/if}
            <div class="step-chain">
              {#each f.steps as s, si}
                {#if si > 0}<span class="arrow">→</span>{/if}
                <span class="step-chip">{stepLabel(s.kind)}</span>
              {/each}
            </div>
          </div>
          <div class="flow-ops">
            <button type="button" class="hk-pill {f.pin_to_super_panel ? 'is-bound' : ''}" title={isEn ? 'Pin to Super Panel (max 2)' : '固定到超级面板快捷项（最多 2 项）'} onclick={() => togglePinSuperPanel(i)}>⚡ {isEn ? 'SP' : '超级面板'}</button>
            <button type="button" class="hk-pill" onclick={() => { dryId = dryId === f.id ? null : f.id; if (dryId === f.id) runDry(f); }}>{isEn ? 'Dry' : '试跑'}</button>
            <button type="button" class="hk-pill" onclick={() => editFlow(f)}>{isEn ? 'Edit' : '编辑'}</button>
            <Switch checked={f.enabled} ariaLabel={f.name} onchange={(v) => toggleEnabled(i, v)} />
            <Button variant="ghost" size="sm" onclick={() => removeFlow(i)}>
              <Icon name="Trash2" size={13} />
            </Button>
          </div>
        </div>
        {#if dryId === f.id}
          <div class="hk-drawer" style="flex-direction:column;align-items:stretch;gap:6px">
            <div style="display:flex;align-items:center;gap:8px">
              <input class="t-chip" style="flex:1;text-align:left;cursor:text" value={drySample} oninput={(e) => (drySample = (e.currentTarget as HTMLInputElement).value)} placeholder={isEn ? 'Sample clipboard…' : '测试输入/剪贴板…'} />
              <button type="button" class="hk-pill is-bound" onclick={() => runDry(f)}>{isEn ? 'Run' : '执行'}</button>
            </div>
            {#if dryRes && dryRes.flow_id === f.id}
              <div class="t-desc mono">
                {#each dryRes.trace || [] as t}<div>[{t.index}] {t.kind} → {t.output}</div>{/each}
                {#if (dryRes.effects || []).length > 0}<div>{isEn ? 'Skipped:' : '预期副作用:'} {(dryRes.effects || []).join(' · ')}</div>{/if}
              </div>
            {/if}
          </div>
        {/if}
        {#if editingHk}
          <div class="hk-drawer" data-flow-hk-drawer={f.id}>
            <div class="t-desc">{isEn ? 'Triggers this workflow directly without opening launcher (auto-avoids fullscreen apps).' : '按下即直接静默触发该工作流（自动继承全屏/远程桌面避让与冲突接管）。'}</div>
            <HotkeyRecorder
              {lang}
              value={f.hotkey || ''}
              presets={FLOW_HK_PRESETS}
              allowDisable={true}
              disabledLabel={isEn ? 'Unbound' : '未绑定'}
              onchange={(spec) => updateFlowHotkey(i, spec)}
            />
          </div>
        {/if}
      </div>
    {/each}
  {/if}
</div>

<div class="t-card creator" style="margin-top:14px">
  <div class="creator-title">{isEn ? 'Create Action Workflow' : '新建动作工作流'}</div>
  <div class="creator-grid">
    <Input size="sm" bind:value={draftName} placeholder={isEn ? 'Flow name (e.g. Clean & Copy)' : '工作流名称（如 剪贴板大写复制）'} />
    <Input size="sm" bind:value={draftKeyword} placeholder={isEn ? 'Trigger keyword (optional, e.g. upper)' : '快捷触发词（可选，如 upper）'} />
  </div>
  <Input size="sm" bind:value={draftDesc} placeholder={isEn ? 'Short description (optional)' : '简要说明（可选）'} />

  <div class="steps-editor">
    {#each draftSteps as step, idx}
      {@const info = stepNeedsValue(step.kind)}
      <div class="step-edit-row">
        <span class="step-num">#{idx + 1}</span>
        <Select
          size="sm"
          minWidth="156px"
          value={step.kind}
          options={stepOptions}
          onchange={(k) => updateDraftStep(idx, { kind: k })}
        />
        {#if info.needs}
          <div class="step-val">
            <Input
              size="sm"
              value={step.value || ''}
              placeholder={info.ph}
              oninput={(v) => updateDraftStep(idx, { value: v })}
            />
          </div>
        {/if}
        {#if draftSteps.length > 1}
          <button type="button" class="hk-pill" disabled={idx === 0} onclick={() => moveDraftStep(idx, -1)}>↑</button>
          <button type="button" class="hk-pill" disabled={idx === draftSteps.length - 1} onclick={() => moveDraftStep(idx, 1)}>↓</button>
          <Button variant="ghost" size="sm" onclick={() => removeDraftStep(idx)}>
            <Icon name="Trash2" size={12} />
          </Button>
        {/if}
      </div>
    {/each}
  </div>

  <div class="creator-foot">
    <Button variant="secondary" size="sm" onclick={addDraftStep}>
      <Icon name="Plus" size={13} />
      {isEn ? 'Add Step' : '追加步骤'}
    </Button>
    <Button variant="primary" size="sm" class="btn-add-flow" disabled={!draftName.trim()} onclick={createFlow}>
      <Icon name="Plus" size={13} />
      {isEn ? 'Save Workflow' : '保存并热重载'}
    </Button>
  </div>
</div>
{@render tomlDev(flowsPath, 'flows.toml', 'flows')}
{/if}

