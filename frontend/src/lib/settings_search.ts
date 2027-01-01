import { collectUnifiedPluginHotkeys } from './hotkeys';
import type { SettingsRuntimeState } from './settingsOps';
import type { CaptureToolHotkeys, PluginEntry, PluginSettingField } from './types';

export type SettingsTabId = 'core' | 'search' | 'hotkeys' | 'flows' | 'plugins' | 'system';

export interface SettingSearchEntry {
  id: string;
  zh: string;
  en: string;
  kw: string;
  tab: SettingsTabId;
  sub?: string;
  pluginId?: string;
  pluginName?: string;
  spec?: string;
  disabled?: boolean;
}

// Compact pipe-delimited rows: id|zh|en|extra_keywords|tab|sub|pluginId
const TABLE = `lang|界面语言|Display Language|中文 英文 locale|core|general
main_hk|主启动器呼出快捷键|Main Launcher Shortcut|热键 summon hotkey 唤起 搜索框|core|general
autostart|开机自动启动|Launch at Login|自启 自启动 托盘 autostart startup boot|core|general
hibernate|隐藏后自动休眠|Auto-Hibernate & RAM|内存 回收延迟 memory idle|core|general
autopreview|右侧自动预览面板|Auto-Show Preview Pane|ctrl+p|core|general
filter_bar|搜索分组筛选栏开关|Group Filter Bar Toggle|分类栏 ctrl+tab|core|general
super_panel|超级面板与划词翻译|Super Panel & Selection Translate|鼠标 长按 右键 中键|core|general
sync_dir|本地网盘与 Git 同步目录|Local Sync Folder|多设备 差异 快照 回退 onedrive nutstore diff snapshot rollback|core|general
backup|脱敏配置备份与迁移|Config Backup & Restore|导出 导入 json export import|core|general
theme|主题配色（浅色 / 深色 / 午夜）|Theme Preset|暗色 外观 light dark midnight|core|appearance
font|界面与结果字体预设|Font Family & Presets|思源 鸿蒙 文楷 更纱 正黑 typography|core|appearance
font_size|标题字号|Font Size|字体 大小 排版 调大 放大|core|appearance
font_weight|标题字重与粗细|Font Weight|字体 加粗 bold|core|appearance
win_size|启动器窗口宽度与行数|Window Width & Max Rows|尺寸 高度 预览宽度 resize|core|appearance
win_pos|窗口位置记忆与重置居中|Window Position & Center Reset|坐标|core|appearance
app_dirs|自定义应用与文档扫描目录|Custom App Scan Folders|文件夹 添加索引 directory|search|indexing
app_depth|目录扫描深度与桌面整理|Folder Scan Depth & Organizers|层数 deskbox pecofence|search|indexing
ev_limits|Everything 文件混排条数|Everything Result Limits|检索 数量|search|indexing
ev_filter|Everything 默认排除与过滤|Everything Exclusions & Filter Syntax|忽略 exclude|search|indexing
ev_syntax|Everything 高级过滤语法|Everything Filter Syntax|自定义 排除 tmp log node_modules|search|indexing
custom_tabs|自定义搜索筛选标签 (@code)|Custom Filter Tabs (@pdf)|过滤 分类 后缀 extension|search|indexing
web_search|快捷网页搜索前缀 (g / gh)|Quick Web Search Prefixes|引擎 网址 url google bing github baidu|search|web
hk_hub|全局快捷键总览与修改|Unified Global Hotkey Hub|热键 绑定 shortcut bind|hotkeys
hk_super|超级面板快捷键|Super Panel Shortcut|唤起 浮窗|hotkeys
hk_plugins|插件全局快捷键（截图 / 贴图 / 剪贴板 / 翻译）|Plugin Global Hotkeys|热键 录屏 识字 capture pin clipboard translate|hotkeys
hk_capture_tools|截图画布标注工具快捷键|In-Capture Tool Hotkeys|矩形 箭头 马赛克 长截图 识字 画笔 canvas|hotkeys
hk_fullscreen|全屏游戏与视频自动避让|Fullscreen Game & Video Auto-Yield|热键 免打扰 避让 禁用快捷键 yield suspend|hotkeys
hk_remote|远程桌面与应用热键避让名单|Remote Desktop & App Yield List|排除 远控 rustdesk mstsc parsec todesk anydesk raylink exclude|hotkeys
hk_host_toggle|远控本机/远端热键切换键|Remote/Local Host Toggle Key|本地 透传 host key rustdesk|hotkeys
hk_restore|移回任务栏恢复本机快捷键|Restore Local Shortcuts at Taskbar|远控 面板 dock|hotkeys
hk_diag|检查快捷键冲突与占用|Hotkey Conflict Diagnostics & Matrix|检查 查占用 占用 排查 失效 诊断 不能用 没反应 conflict rescue probe|hotkeys
flows|动作工作流管道与热键|Action Workflows & Shortcuts|自动化 试跑 场景模板 cleanpaste flow pipeline template|flows|flows
snippets|快捷短语与文本模板 (snip)|Quick Snippets & Templates|代码片段 日期 变量 uuid|flows|snippets
mcp|MCP 外部工具服务配置|MCP Tool Services|AI 连通 filesystem github sqlite probe|flows|mcp
scripts|本地单文件脚本命令与精选库|Local Script Commands & Gallery|脚本 sh py ps1 bash python powershell docker git 音频 哈希|flows|scripts
mcp_dev|工作流与 MCP 开发者选项|Flows & MCP Developer Options|mcp.toml flows.toml snippets.toml stdio|flows|mcp
plugins_list|已安装插件管理与体检|Installed Plugins & Health|启用 停用 权限 permission|plugins|installed
plug_capture|截图、贴图与录屏插件设置|Screenshot, Pin & Record Plugin|长截图 拼图 透明度 保存目录 capture|plugins|installed|dev.tomoyo.capture
plug_clipboard|剪贴板历史与隐私排除设置|Clipboard History & Blocklist|复制 黑名单 图片 exclude|plugins|installed|dev.tomoyo.clipboard
plug_translate|多源翻译引擎与密钥设置|Translator Engines & API Keys|划词 deepl openai ollama|plugins|installed|dev.tomoyo.translate
plug_ocr|离线识字 OCR 插件设置|Offline OCR Plugin|截屏取字 语言识别|plugins|installed|dev.tomoyo.ocr
plug_notes|本地 Markdown 备忘录设置|Local Markdown Notes Plugin|笔记 速记 memo|plugins|installed|dev.tomoyo.notes
store|插件市场与装机套件|Plugin Store & Starter Packs|商店 下载 安装 升级 zip url catalog|plugins|store
updates|检查更新与自动升级|Check Updates & Auto-Upgrade|新版本 更新源 仓库 github fork release|system|updates
logs|运行日志、崩溃与诊断报告|Runtime Logs & Diagnostics|报错 错误 归档 error crash log|system|logs`;

export const SETTINGS_SEARCH_INDEX: SettingSearchEntry[] = TABLE.split('\n').map((line) => {
  const [id, zh, en, kw, tab, sub, pluginId] = line.split('|');
  return { id, zh, en, kw, tab: tab as SettingsTabId, sub: sub || undefined, pluginId: pluginId || undefined };
});

const TAB_LABELS: Record<string, [string, string]> = {
  'core:general': ['常规', 'General'],
  'core:appearance': ['外观', 'Appearance'],
  'search:indexing': ['搜索过滤', 'Search'],
  'search:web': ['网页搜索', 'Web'],
  hotkeys: ['热键治理', 'Hotkeys'],
  'flows:flows': ['工作流', 'Flows'],
  'flows:snippets': ['短语库', 'Snippets'],
  'flows:mcp': ['MCP', 'MCP'],
  'flows:scripts': ['脚本命令', 'Scripts'],
  'plugins:installed': ['已装插件', 'Plugins'],
  'plugins:store': ['插件市场', 'Store'],
  'system:updates': ['更新', 'Updates'],
  'system:logs': ['日志', 'Logs'],
};

export function formatSearchHitPath(entry: Pick<SettingSearchEntry, 'tab' | 'sub' | 'pluginName'>, lang: 'zh' | 'en' = 'zh'): string {
  if (entry.pluginName) return entry.pluginName;
  const pair = TAB_LABELS[entry.sub ? `${entry.tab}:${entry.sub}` : entry.tab] || TAB_LABELS[entry.tab] || [entry.tab, entry.tab];
  return lang === 'en' ? pair[1] : pair[0];
}

export const CAP_TOOLS = 'rect:矩形:Rect|ellipse:椭圆:Ellipse|arrow:箭头:Arrow|pen:画笔:Pen|highlighter:荧光笔:Highlight|mosaic:马赛克:Mosaic|step:序号:Step|text:文字:Text|scroll:长截图:Scroll|pin:贴图:Pin|ocr:识字:OCR|ocr_copy:取字复制:Copy OCR|translate:翻译:Translate|record:录屏:Record'
    .split('|').map((s) => { const [k, zh, en] = s.split(':'); return { k: k as keyof CaptureToolHotkeys, zh, en }; });

type SearchState = Pick<SettingsRuntimeState, 'cfg' | 'plugins' | 'flows'>;

export function pluginFieldValue(cfg: SearchState['cfg'], p: PluginEntry, field: PluginSettingField) {
  const bag = cfg.plugin_settings?.[p.id.toLowerCase()] ?? cfg.plugin_settings?.[p.id];
  return bag?.[field.key] ?? field.default ?? (field.type === 'bool' ? false : field.type === 'number' ? field.min ?? 0 : '');
}

// Share visibility with the plugin editor. Index labels and IDs only, never stored values.
export function visiblePluginFields(cfg: SearchState['cfg'], p: PluginEntry) {
  const fields = p.settings_schema || [];
  return fields.filter(({ visible_if: when }) => {
    if (!when) return true;
    const dep = fields.find((field) => field.key === when.key);
    const value = dep ? pluginFieldValue(cfg, p, dep) : cfg.plugin_settings?.[p.id.toLowerCase()]?.[when.key];
    return value === when.equals;
  });
}

const fixedKeys: Record<string, string> = { autopreview: 'ctrl+p', filter_bar: 'ctrl+tab' };
const actionNames: Record<string, string> = {
  region: 'Region Screenshot', pin_clipboard: 'Pin Image', ocr: 'Capture OCR',
  record: 'Screen Recording', scroll: 'Scrolling Screenshot', repeat_region: 'Repeat Last Region',
  toggle_pins: 'Toggle Pins', open_cb: 'Clipboard History', selection_translate: 'Translate Selection',
};

// Use the same resolved overrides (including explicit unbinds) as the editing rows.
function liveEntries({ cfg, plugins, flows }: SearchState): SettingSearchEntry[] {
  const items: SettingSearchEntry[] = SETTINGS_SEARCH_INDEX.map((item) => {
    if (item.id === 'hk_host_toggle') return { ...item, spec: cfg.hotkey_local_toggle ?? 'Ctrl+Alt+Space' };
    if (item.id === 'main_hk') return { ...item, spec: cfg.hotkey };
    if (item.id === 'hk_super') return { ...item, spec: cfg.super_panel?.hotkey ?? 'Alt+Q', disabled: cfg.super_panel?.enabled === false };
    return item;
  });
  for (const row of collectUnifiedPluginHotkeys(plugins, cfg)) {
    items.push({
      id: row.slotKey, tab: 'hotkeys', zh: row.label, en: actionNames[row.hotkeyId] || row.label,
      kw: row.hotkeyId + ' 快捷键', spec: row.activeSpec, disabled: !row.pluginEnabled,
    });
  }
  for (const p of plugins) {
    for (const field of visiblePluginFields(cfg, p)) {
      items.push({
        id: 'param:' + p.id.toLowerCase() + ':' + field.key, tab: 'plugins', sub: 'installed',
        pluginId: p.id, pluginName: p.name, zh: field.label, en: field.label,
        kw: [p.name, field.section, field.key.replaceAll('_', ' ')].join(' '),
      });
    }
  }
  for (const tool of CAP_TOOLS) {
    items.push({
      id: 'canvas:' + tool.k, tab: 'hotkeys', zh: tool.zh + '（截图内）', en: tool.en + ' (Canvas)',
      kw: '标注 画布 工具 快捷键', spec: cfg.capture.tool_hotkeys[tool.k],
    });
  }
  for (const f of flows) {
    if (f.hotkey?.trim()) items.push({
      id: 'flow:' + f.id, tab: 'hotkeys', zh: f.name, en: f.name, kw: '工作流 workflow 快捷键 ' + f.keyword,
      spec: f.hotkey, disabled: !f.enabled,
    });
  }
  return items;
}

function normalize(text: string) {
  return text.normalize('NFKC').toLowerCase().replace(/空格键?|spacebar/g, 'space').replace(/control/g, 'ctrl')
    .replace(/\b(ctrl|shift|alt|win)\s+(?=[a-z0-9])/g, '$1+').replace(/\s*\+\s*/g, '+').replace(/截屏|屏幕截图|screenshots?/g, '截图')
    .replace(/远程桌面|远程|远端|remote(?: desktop)?/g, '远控')
    .replace(/热键|键位|组合键|按键|shortcuts?|hot ?keys?/g, '快捷键')
    .replace(/剪切板/g, '剪贴板').replace(/暗黑|夜间|暗色/g, '深色');
}

// Split common terms even without spaces. Keep key chords intact so F1 never matches F10.
function queryTerms(raw: string) {
  return normalize(raw).replace(/截图内|截图中/g, '画布').replace(/保存路径/g, '保存目录')
    .replace(/(?:怎么|如何|帮我|我想|在哪里|在哪|一下|设置成|设置为|修改|更改|调整|更换|改|的|\b(?:change|edit|how to|set)\b)/g, ' ')
    .replace(/(截图|翻译|录屏|贴图|识字|剪贴板|面板)键/g, '$1 快捷键')
    .replace(/(快捷键|远控|截图|剪贴板|启动器|超级面板|开机|启动|全屏|冲突|本机|同步|字体|主题|插件|翻译|画布|工作流|贴图|录屏|任务栏|[a-z0-9]+(?:\+[a-z0-9]+)+)/g, ' $1 ')
    .split(/\s+/).filter(Boolean);
}

export function searchSettingsEntries(query: string, limit = 8, state?: SearchState): SettingSearchEntry[] {
  const terms = queryTerms(query);
  if (!terms.length) return [];
  const scored: Array<{ item: SettingSearchEntry; score: number }> = [];
  for (const item of state ? liveEntries(state) : SETTINGS_SEARCH_INDEX) {
    const title = normalize(item.zh + ' ' + item.en);
    const remoteCapture = item.id === 'hk_host_toggle' && terms.some((t) => /^(远控|本机|本地|rustdesk)$/.test(t));
    const hay = title + ' ' + normalize(item.kw) + (remoteCapture ? ' 截图' : '');
    const key = normalize(item.spec || fixedKeys[item.id] || '');
    if (!terms.every((t) => (t.includes('+') || /^f\d+$/.test(t)) ? t === key : hay.includes(t) || t === key)) continue;
    const exactKey = terms.includes(key);
    const score = (exactKey ? 100 : 0) + (item.spec !== undefined ? 4 : 0)
      + terms.filter((t) => title.includes(t)).length * 2
      + (item.id === 'dev.tomoyo.capture:region' && terms.includes('截图') ? 3 : 0)
      + (item.id === 'hk_hub' && terms.length === 1 && terms[0] === '快捷键' ? 10 : 0)
      + (item.id.startsWith('param:') && terms.some((t) => title.includes(t)) ? 1 : 0)
      + (item.id === 'hk_remote' && terms.includes('rustdesk') ? 6 : 0)
      - (item.id.startsWith('canvas:') ? 2 : 0)
      - (item.disabled ? 1 : 0);
    scored.push({ item, score });
  }
  scored.sort((a, b) => b.score - a.score);
  return scored.slice(0, limit).map((s) => s.item);
}

// Sections owned by the flow/plugin workbenches have their own stable entry points.
const destinations: Record<string, string> = {
  flows: '[data-flow-templates]', snippets: '.creator', mcp: '.mcp-form', scripts: '[data-script-presets]', mcp_dev: '[data-mcp-dev]',
  plugins_list: '.mod-card .t-input-wrap', store: '.store-toolbar .t-input-wrap',
  web_search: '.web-bar', updates: '.hero-acts', logs: '.log-toolbar', hk_plugins: '[data-plugin-hk]',
};

export function revealSetting(id: string) {
  const pane = document.querySelector<HTMLElement>('.scroll');
  if (!pane) return;
  const selector = id.startsWith('plug_') ? '[data-plugin-drawer] .v2-row, .mod-card .t-input-wrap' : destinations[id];
  const row = (selector && pane.querySelector<HTMLElement>(selector))
    || [...pane.querySelectorAll<HTMLElement>('[data-setting]')].find((el) => el.dataset.setting === id);
  if (!row) { pane.scrollTo?.(0, 0); return; }
  const drawer = row.closest<HTMLDetailsElement>('details');
  if (drawer && !drawer.open) {
    if (id === 'hk_diag') drawer.querySelector('summary')?.click();
    else drawer.open = true;
  }
  const control = row.querySelector<HTMLElement>(id === 'hk_diag' ? 'summary' : id === 'ev_syntax' || id.startsWith('param:') ? 'input, .t-hk-box' :
    '.t-hk-box, .t-seg-btn.is-active, .t-btn-primary:not([disabled])')
    ?? row.querySelector<HTMLElement>('input:not([disabled]):not([type="file"]),button:not([disabled]),summary,[tabindex="0"]');
  if (!control) row.tabIndex = -1;
  const focus = control || row;
  focus.focus({ preventScroll: true });
  focus.scrollIntoView?.({ block: 'center', inline: 'nearest' });
  const mark = row.tagName === 'DETAILS' || row.hasAttribute('data-flow-templates') ? focus : row;
  mark.animate?.([{ boxShadow: '0 0 0 3px var(--accent)' }, { boxShadow: '0 0 0 3px transparent' }], 1700);
}
