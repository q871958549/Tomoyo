import type { Lang } from './i18n';
import type { WorkflowDef, WorkflowStep } from './types';

/** Authoritative 1:1 mirror of `FlowStepKind` in `crates/tomoyo-core/src/flows.rs`. */
export const VALID_FLOW_STEP_KINDS = [
  'read_clipboard', 'capture_region', 'capture_ocr', 'capture_translate',
  'trim', 'single_line', 'trim_lines', 'uppercase', 'lowercase', 'url_encode',
  'template', 'regex_replace', 'llm_transform', 'run_script', 'mcp_call', 'copy_text', 'paste_text', 'open_url', 'open_path',
  'launch_translate', 'save_note', 'fill_query', 'window_layout',
  'if_contains', 'if_regex', 'else_branch', 'fallback', 'toast',
] as const;

export type ValidFlowStepKind = (typeof VALID_FLOW_STEP_KINDS)[number];

export const STEP_META = `read_clipboard|读取剪贴板|Read Clipboard|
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
regex_replace|正则提取/替换|Regex Replace|/[A-Z]+-\d+/$0/ge 或 a => b
llm_transform|本地/AI 文本处理|Local / AI Transform|系统提示词
run_script|运行本地脚本|Run Local Script|脚本触发词或文件名（如 sha / jwt）
mcp_call|调用 MCP 工具|Call MCP Tool|server/tool {"query": {{text_json}}}
copy_text|复制到剪贴板|Copy to Clipboard|
paste_text|直贴回原窗口|Paste to Window|
launch_translate|多源翻译|Launch Translate|
save_note|存为本地备忘|Save Local Note|备忘标题（可选）
open_url|打开网页|Open URL|https://example.com/?q={{text}}
open_path|打开路径|Open Path|/path/to/file
fill_query|预填启动器指令|Fill Launcher Query|note + 摘录 :: {{text}}
window_layout|窗口布局预设|Window Layout|left / right / center / max
if_contains|条件：含关键词|If Contains|error / panic / warn（前缀 ! 取反）
if_regex|条件：正则匹配|If Regex|/^https?:\/\/\S+$/i 或 !/err/i
else_branch|否则分支 (Else)|Else Branch|可选替换文本，留空则执行下一步
fallback|空值/失败兜底|Fallback|兜底文本 ({{input}})
toast|底部提示|Show Toast|完成提示语`.split('\n').map((r) => {
  const [value, zh, en, ph] = r.split('|');
  return { value: value as ValidFlowStepKind, zh, en, needsVal: !!ph, ph: ph || '' };
});

export interface FlowScenarioTemplate {
  id: string;
  keyword: string;
  zhName: string;
  enName: string;
  zhDesc: string;
  enDesc: string;
  steps: (isEn: boolean) => WorkflowStep[];
}

export const FLOW_SCENARIO_TEMPLATES: FlowScenarioTemplate[] = [
  {
    id: 'tpl_shot_ocr_zh',
    keyword: 'shotzh',
    zhName: '截图识字，打开翻译',
    enName: 'Capture text and open translator',
    zhDesc: '框选后离线识字，再打开翻译。自行选择复制原文或译文。',
    enDesc: 'Select a region for offline OCR, then choose what to copy in Translator.',
    steps: () => [{ kind: 'capture_translate', value: '' }],
  },
  {
    id: 'tpl_sel_tr_clip',
    keyword: 'trclip',
    zhName: '翻译输入或剪贴板文本并复制',
    enName: 'Translate input or clipboard and copy',
    zhDesc: '优先用传入的文字，否则读取剪贴板。用配置的模型翻译并复制。',
    enDesc: 'Use supplied text or the clipboard. Translate with your model and copy.',
    steps: (isEn) => [
      { kind: 'read_clipboard', value: '' },
      { kind: 'trim', value: '' },
      { kind: 'llm_transform', value: isEn ? 'Translate into natural Chinese (or English if already Chinese). Return translation only:' : '将以下内容准确翻译为自然流畅的简体中文（若已是中文则译为英文），仅输出译文：' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'Translated & copied to clipboard' : '已翻译并写入剪贴板' },
    ],
  },
  {
    id: 'tpl_clip_md_link',
    keyword: 'mdlink',
    zhName: '剪贴板链接转 Markdown 引用格式',
    enName: 'Clipboard URL to Markdown Link',
    zhDesc: '读取剪贴板链接 → 拼装为 [Link]({{text}}) → 写回剪贴板',
    enDesc: 'Read clipboard URL → format as [Link]({{text}}) → copy to clipboard',
    steps: (isEn) => [
      { kind: 'read_clipboard', value: '' },
      { kind: 'trim', value: '' },
      { kind: 'template', value: '[Link]({{text}})' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'Copied Markdown link' : '已转为 Markdown 引用格式并复制' },
    ],
  },
  {
    id: 'tpl_clip_clean',
    keyword: 'cleanlines',
    zhName: '剪贴板文本去空行与首尾空白整理',
    enName: 'Strip Blank Lines & Trim Clipboard',
    zhDesc: '读取剪贴板 → 清理首尾空白与多余空行 → 写回纯净文本',
    enDesc: 'Read clipboard → trim edges & remove blank lines → copy clean text',
    steps: (isEn) => [
      { kind: 'read_clipboard', value: '' },
      { kind: 'trim', value: '' },
      { kind: 'trim_lines', value: '' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'Cleaned blank lines & copied' : '已去除空行与首尾空白并写回剪贴板' },
    ],
  },
  {
    id: 'tpl_uuid_ts',
    keyword: 'uuidts',
    zhName: '快速生成 UUID / 时间戳写入剪贴板',
    enName: 'Generate UUID & Timestamp to Clipboard',
    zhDesc: '一键生成标准 UUID v4 与当前时间戳并写入剪贴板',
    enDesc: 'Generate a fresh UUID v4 & current timestamp straight into clipboard',
    steps: (isEn) => [
      { kind: 'template', value: '{{uuid}} · {{datetime}} ({{unix}})' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'Copied UUID & timestamp' : '已生成 UUID / 时间戳并写入剪贴板' },
    ],
  },
  {
    id: 'tpl_shot_err_diag',
    keyword: 'errdiag',
    zhName: '截图报错 → 提取代码并 AI 诊断',
    enName: 'Capture Error → Extract Code & AI Diagnose',
    zhDesc: '框选报错截图 → 离线 OCR 提取代码与堆栈 → 联动本地 AI 诊断根因与修复步骤',
    enDesc: 'Capture error region → offline OCR code/stack trace → diagnose root cause & fix steps with AI',
    steps: (isEn) => [
      { kind: 'capture_ocr', value: '' },
      { kind: 'trim_lines', value: '' },
      { kind: 'fill_query', value: 'ai diag {{text}}' },
      { kind: 'toast', value: isEn ? 'Captured error — press Ctrl+Shift+A in OCR or run ai diag' : '已启动报错截图识字，可在 OCR 面板一键 AI 诊断 (Ctrl+Shift+A)' },
    ],
  },
  {
    id: 'tpl_sel_script_sha',
    keyword: 'shaclip',
    zhName: '剪贴板文本调用本地脚本算哈希',
    enName: 'Hash Clipboard via Local Script',
    zhDesc: '读取剪贴板 → 调用本地 sha 脚本计算摘要 → 写回剪贴板',
    enDesc: 'Read clipboard → run local sha script → copy digest back',
    steps: (isEn) => [
      { kind: 'read_clipboard', value: '' },
      { kind: 'trim', value: '' },
      { kind: 'run_script', value: 'sha' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'Hashed via local script & copied' : '已通过本地脚本计算摘要并复制' },
    ],
  },
  {
    id: 'tpl_clip_extract_id',
    keyword: 'regid',
    zhName: '正则提取单号/链接',
    enName: 'Extract IDs / URLs',
    zhDesc: '提取剪贴板中的单号或链接并复制',
    enDesc: 'Extract IDs or URLs from clipboard',
    steps: (isEn) => [
      { kind: 'read_clipboard', value: '' },
      { kind: 'regex_replace', value: '/(?:https?:\\/\\/\\S+|[A-Z]{2,}-\\d+)/$0/ge' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'Extracted & copied' : '已提取并复制' },
    ],
  },
  {
    id: 'tpl_mcp_clip_call',
    keyword: 'mcpkb',
    zhName: '剪贴板调用本地 MCP 工具',
    enName: 'Call Local MCP Tool',
    zhDesc: '剪贴板文本按需调用 MCP 并复制',
    enDesc: 'Query local MCP with clipboard',
    steps: (isEn) => [
      { kind: 'read_clipboard', value: '' },
      { kind: 'trim', value: '' },
      { kind: 'mcp_call', value: 'timmy-ops/kb_search {"query": {{text_json}}}' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'MCP result copied' : 'MCP 结果已复制' },
    ],
  },
  {
    id: 'tpl_smart_clip_route',
    keyword: 'smartclip',
    zhName: '智能剪贴板分流（链接/文本）',
    enName: 'Smart Clipboard Router',
    zhDesc: '链接自动转 Markdown 引用，普通文本合并单行并空值兜底',
    enDesc: 'Formats URLs as Markdown links, collapses text to one line with fallback',
    steps: (isEn) => [
      { kind: 'read_clipboard', value: '' },
      { kind: 'trim', value: '' },
      { kind: 'if_regex', value: '/^https?:\\/\\/\\S+$/i' },
      { kind: 'template', value: '[Link]({{text}})' },
      { kind: 'else_branch', value: '' },
      { kind: 'single_line', value: '' },
      { kind: 'fallback', value: '{{clipboard}}' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'Smart-routed & copied' : '已按内容分流并复制' },
    ],
  },
];

export function instantiateFlowTemplate(
  templateId: string,
  existingFlows: WorkflowDef[],
  lang: Lang = 'zh',
): WorkflowDef | null {
  const tpl = FLOW_SCENARIO_TEMPLATES.find((t) => t.id === templateId);
  if (!tpl) return null;
  const isEn = lang === 'en';
  const usedIds = new Set(existingFlows.map((f) => f.id.toLowerCase()));
  const usedKws = new Set(existingFlows.map((f) => (f.keyword || '').toLowerCase()).filter(Boolean));

  let id = tpl.id;
  let seq = 2;
  while (usedIds.has(id.toLowerCase())) {
    id = `${tpl.id}_${seq++}`.slice(0, 36);
  }
  let keyword = tpl.keyword;
  let kSeq = 2;
  while (usedKws.has(keyword.toLowerCase())) {
    keyword = `${tpl.keyword}${kSeq++}`.slice(0, 24);
  }
  const suffix = id === tpl.id ? '' : ` #${seq - 1}`;
  return {
    id,
    name: `${isEn ? tpl.enName : tpl.zhName}${suffix}`,
    keyword,
    hotkey: '',
    description: isEn ? tpl.enDesc : tpl.zhDesc,
    enabled: true,
    pin_to_super_panel: false,
    steps: tpl.steps(isEn),
  };
}

export function appendFlowFromTemplate(
  templateId: string,
  existingFlows: WorkflowDef[],
  lang: Lang = 'zh',
): WorkflowDef[] {
  if (existingFlows.length >= 32) return existingFlows;
  const created = instantiateFlowTemplate(templateId, existingFlows, lang);
  return created ? [...existingFlows, created] : existingFlows;
}
