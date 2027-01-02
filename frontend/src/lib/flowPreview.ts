import type { WorkflowStep } from './types';

// Examples are illustrative. Opening a template must not read real clipboard data
// or run any capture, paste, or model request.
const examples: Record<string, [string, string, string, string]> = {
  tpl_shot_ocr_zh: ['图片里的 Thank you', '打开翻译窗口，保留原剪贴板', 'Image with “Thank you”', 'Translator opens, clipboard unchanged'],
  tpl_sel_tr_clip: ['Good morning', '早上好', 'Good morning', '早上好'],
  tpl_clip_md_link: ['https://example.org', '[Link](https://example.org)', 'https://example.org', '[Link](https://example.org)'],
  tpl_clip_clean: ['  第一行\n\n第二行  ', '第一行\n第二行', '  One\n\nTwo  ', 'One\nTwo'],
  tpl_uuid_ts: ['当前时间', 'UUID · 日期时间 (时间戳)', 'Current time', 'UUID · date and time (timestamp)'],
  tpl_sel_script_sha: ['hello', '本地脚本输出的 SHA-256 摘要', 'hello', 'SHA-256 digest from local script'],
  tpl_clip_extract_id: ['fix PROJ-12 https://a.dev', 'PROJ-12\nhttps://a.dev', 'fix PROJ-12 https://a.dev', 'PROJ-12\nhttps://a.dev'],
  tpl_mcp_clip_call: ['wayland', 'MCP 返回的检索结果', 'wayland', 'Result from local MCP tool'],
  tpl_smart_clip_route: ['https://tomoyo.dev', '[Link](https://tomoyo.dev)', '  hello\nworld  ', 'hello world'],
};

export function flowExample(id: string, en: boolean) {
  return examples[id]?.slice(en ? 2 : 0, en ? 4 : 2) ?? [];
}

export function flowEffects(steps: WorkflowStep[], en: boolean) {
  const at = steps.findIndex(s => s.kind === 'capture_translate');
  const kinds = new Set(steps.slice(0, at < 0 ? steps.length : at + 1).map(s => s.kind));
  const hints: string[] = [];
  const add = (zh: string, eng: string) => hints.push(en ? eng : zh);
  if (kinds.has('capture_translate') || kinds.has('launch_translate')) add('翻译可能联网', 'Translation may go online');
  if (kinds.has('llm_transform')) add('使用模型，可能联网', 'Model may go online');
  if (kinds.has('run_script')) add('执行本地脚本', 'Runs local script');
  if (kinds.has('mcp_call')) add('调用本地 MCP 工具', 'Calls local MCP tool');
  if (kinds.has('if_regex') || kinds.has('else_branch')) add('按条件分支执行', 'Branches by condition');
  if (kinds.has('copy_text') || kinds.has('paste_text')) add('写入剪贴板', 'Writes clipboard');
  if (kinds.has('paste_text')) add('粘贴回原窗口', 'Pastes into previous window');
  if (kinds.has('save_note')) add('写入便签', 'Saves a note');
  if (kinds.has('open_url')) add('打开网页', 'Opens a website');
  if (at >= 0 && at < steps.length - 1) add('截图翻译后结束，后续步骤不执行', 'Steps after screenshot translation are skipped');
  return hints.join(' · ');
}
