<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { postHost } from '../../lib/ipc';
  import type { Lang } from '../../lib/i18n';
  import type { McpProbeResult, McpServerEntry } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import Input from '../../lib/ui/Input.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  interface Props {
    lang: Lang;
    servers: McpServerEntry[];
    mcpPath: string;
    probingName: string;
    probeResult: McpProbeResult | null;
    onSaveServers: (next: McpServerEntry[]) => void;
    onProbeServer: (srv: McpServerEntry) => void;
  }

  let { lang, servers, mcpPath, probingName, probeResult, onSaveServers, onProbeServer }: Props = $props();
  let isEn = $derived(lang === 'en');
  let name = $state(''), command = $state(''), argsStr = $state(''), envStr = $state(''), editing = $state<string | null>(null);

  function splitArgs(raw: string): string[] {
    const t = raw.trim();
    if (!t) return [];
    if (t.startsWith('[')) { try { const p = JSON.parse(t); if (Array.isArray(p)) return p.map(String).filter(Boolean); } catch {} }
    return t.split(/\s+/).filter(Boolean);
  }
  function parseEnv(raw: string): Record<string, string> {
    const out: Record<string, string> = {};
    for (const part of raw.split(/[;\n]+/)) {
      const idx = part.indexOf('=');
      if (idx > 0) out[part.slice(0, idx).trim()] = part.slice(idx + 1).trim();
    }
    return out;
  }
  function editServer(s: McpServerEntry) {
    editing = s.name; name = s.name; command = s.command;
    argsStr = (s.args || []).join(' ');
    envStr = Object.entries(s.env || {}).map(([k, v]) => `${k}=${v}`).join('; ');
  }
  function resetForm() { editing = null; name = ''; command = ''; argsStr = ''; envStr = ''; }
  function saveServer() {
    const n = name.trim(), c = command.trim();
    if (!n || !c) return;
    const prev = editing ? servers.find((s) => s.name.toLowerCase() === editing!.toLowerCase()) : undefined;
    const row: McpServerEntry = { name: n, command: c, args: splitArgs(argsStr), env: parseEnv(envStr), enabled: prev ? prev.enabled : true };
    const filtered = servers.filter((s) => s.name.toLowerCase() !== (editing || n).toLowerCase() && s.name.toLowerCase() !== n.toLowerCase());
    onSaveServers([...filtered, row]);
    resetForm();
  }
</script>

<div class="tab-head">
  <h2>{isEn ? 'MCP Tool Services' : 'MCP 外部工具服务'}</h2>
  <p class="tab-lead">{isEn ? 'Connect local file, Git, or database tools for AI workflows; started only on demand.' : '为 AI 助手连接本地文件、Git 或数据库等工具，仅在调用时按需启动。'}</p>
</div>

<div class="t-card mcp-list">
  {#if servers.length === 0}
    <div class="empty-msg">{isEn ? 'No MCP servers configured yet.' : '暂无 MCP 服务，可在下方添加本地工具服务。'}</div>
  {:else}
    {#each servers as s (s.name)}
      <div class="mcp-item">
        <div class="mcp-row" class:is-off={!s.enabled}>
          <div class="mcp-main">
            <div class="mcp-top">
              <Icon name="Zap" size={14} class="mcp-ico" />
              <span class="t-label">{s.name}</span>
              <span class="t-pill mono">{s.command} {(s.args || []).join(' ')}</span>
              {#if Object.keys(s.env || {}).length > 0}
                <span class="t-pill">{Object.keys(s.env).length} env</span>
              {/if}
            </div>
            {#if probeResult && probeResult.name.toLowerCase() === s.name.toLowerCase()}
              <div class="mcp-probe" class:is-bad={!probeResult.ok}>
                <div class="mcp-phead">
                  <Icon name={probeResult.ok ? 'CheckCircle2' : 'AlertCircle'} size={13} />
                  <span>{probeResult.message}</span>
                  {#if probeResult.elapsed_ms !== undefined}<span class="t-pill">{probeResult.elapsed_ms} ms</span>{/if}
                </div>
                {#if probeResult.tools?.length}
                  <div class="tool-chips">{#each probeResult.tools as tool (tool.name)}<span class="t-pill mono" title={tool.description || ''}>{tool.name}</span>{/each}</div>
                {/if}
              </div>
            {/if}
          </div>
          <div class="mcp-ops">
            <button type="button" class="cfg-pill" disabled={probingName === s.name} onclick={() => onProbeServer(s)}>{probingName === s.name ? '…' : (isEn ? 'Probe' : '测试连通')}</button>
            <button type="button" class="hk-pill" onclick={() => editServer(s)}>{isEn ? 'Edit' : '编辑'}</button>
            <Switch checked={s.enabled} onchange={(v) => onSaveServers(servers.map((r) => (r.name === s.name ? { ...r, enabled: v } : r)))} />
            <button type="button" class="hk-pill" onclick={() => onSaveServers(servers.filter((r) => r.name !== s.name))}>×</button>
          </div>
        </div>
      </div>
    {/each}
  {/if}
</div>

<div class="t-card mcp-form" style="margin-top: 12px;">
  <div class="form-title">{editing ? (isEn ? `Edit: ${editing}` : `编辑服务：${editing}`) : (isEn ? 'Add MCP Tool Server' : '添加 MCP 工具服务')}</div>
  <div class="form-grid">
    <Input size="sm" bind:value={name} placeholder={isEn ? 'Name (filesystem)' : '服务名（如 filesystem）'} />
    <Input size="sm" mono bind:value={command} placeholder={isEn ? 'Command (npx / uvx)' : '命令（如 npx / uvx）'} />
  </div>
  <div class="form-grid">
    <Input size="sm" mono bind:value={argsStr} placeholder={isEn ? 'Args (space separated)' : '参数（空格分隔）'} />
    <Input size="sm" mono bind:value={envStr} placeholder={isEn ? 'Env KEY=VAL; KEY2=VAL2' : '环境变量 KEY=VAL（可选）'} />
  </div>
  <div class="form-foot">
    <div>
      {#if editing}
        <Button variant="ghost" size="sm" onclick={resetForm}>{isEn ? 'Cancel' : '取消编辑'}</Button>
      {/if}
    </div>
    <Button variant="primary" size="sm" disabled={!name.trim() || !command.trim()} onclick={saveServer}>
      <Icon name="Plus" size={13} />{editing ? (isEn ? 'Update & Save' : '保存修改') : (isEn ? 'Save Server' : '添加并刷新缓存')}
    </Button>
  </div>
</div>

<details class="t-card adv-details" style="margin-top:12px" data-mcp-dev>
  <summary class="adv-sum"><span class="adv-sum-left">{isEn ? 'Advanced / Developer Options' : '高级 / 开发者选项'}</span></summary>
  <div class="adv-body slot-head">
    <div class="t-desc">{isEn ? 'Uses STDIO JSON-RPC transport (0 MB idle); config stored in mcp.toml.' : '采用按需 STDIO JSON-RPC 通信（空闲零驻留），配置文件位于 mcp.toml。'}</div>
    {#if mcpPath}
      <Button variant="secondary" size="sm" onclick={() => postHost({ cmd: 'reveal_path', path: mcpPath })}>
        <Icon name="FolderOpen" size={13} />{isEn ? 'Reveal mcp.toml' : '定位 mcp.toml'}
      </Button>
    {/if}
  </div>
</details>

