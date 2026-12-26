import type { Lang } from './i18n';
import type { WorkflowDef, WorkflowStep } from './types';

/** Authoritative 1:1 mirror of `FlowStepKind` in `crates/tomoyo-core/src/flows.rs`. */
export const VALID_FLOW_STEP_KINDS = [
  'read_clipboard', 'capture_region', 'capture_ocr', 'capture_translate',
  'trim', 'single_line', 'trim_lines', 'uppercase', 'lowercase', 'url_encode',
  'template', 'llm_transform', 'copy_text', 'paste_text', 'open_url', 'open_path',
  'launch_translate', 'save_note', 'fill_query', 'window_layout',
  'if_contains', 'fallback', 'toast',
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
llm_transform|本地/AI 文本处理|Local / AI Transform|系统提示词
copy_text|复制到剪贴板|Copy to Clipboard|
paste_text|直贴回原窗口|Paste to Window|
launch_translate|多源翻译|Launch Translate|
save_note|存为本地备忘|Save Local Note|备忘标题（可选）
open_url|打开网页|Open URL|https://example.com/?q={{text}}
open_path|打开路径|Open Path|/path/to/file
fill_query|预填启动器指令|Fill Launcher Query|note + 摘录 :: {{text}}
window_layout|窗口布局预设|Window Layout|left / right / center / max
if_contains|条件：含关键词|If Contains|error / panic / warn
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
    zhName: '截图识字并译成中文',
    enName: 'Capture OCR & Translate to Chinese',
    zhDesc: '框选屏幕 → 离线 OCR 识字 → 自动拉起中文翻译与复制通知',
    enDesc: 'Capture screen region → offline OCR → translate to Chinese & notify',
    steps: (isEn) => [
      { kind: 'capture_translate', value: '' },
      { kind: 'copy_text', value: '' },
      { kind: 'toast', value: isEn ? 'Captured OCR & opened Chinese translation' : '已完成截图识字并打开中文翻译' },
    ],
  },
  {
    id: 'tpl_sel_tr_clip',
    keyword: 'trclip',
    zhName: '选中文字一键翻译写入剪贴板',
    enName: 'Translate Selection to Clipboard',
    zhDesc: '读取选中文本/剪贴板 → 翻译整理 → 直接写入剪贴板',
    enDesc: 'Read selected/clipboard text → translate → write straight to clipboard',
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
