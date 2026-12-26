export type SettingsTabId = 'core' | 'search' | 'hotkeys' | 'flows' | 'plugins' | 'system';

export interface SettingSearchEntry {
  id: string;
  zh: string;
  en: string;
  kw: string;
  tab: SettingsTabId;
  sub?: string;
  pluginId?: string;
}

// Compact pipe-delimited rows: id|zh|en|extra_keywords|tab|sub|pluginId (38 entries across all 6 tabs & sub-tabs)
const TABLE = `lang|界面语言|Display Language|中文 英文 locale|core|general
main_hk|主启动器呼出快捷键|Main Launcher Shortcut|热键 alt+space summon hotkey|core|general
autostart|开机静默自启|Launch at Login|启动 托盘 autostart startup boot|core|general
hibernate|隐藏后自动休眠|Auto-Hibernate & RAM|内存 回收延迟 memory idle|core|general
autopreview|右侧自动预览面板|Auto-Show Preview Pane|ctrl+p|core|general
filter_bar|搜索分组筛选栏开关|Group Filter Bar Toggle|分类栏 ctrl+tab|core|general
super_panel|超级面板与划词翻译|Super Panel & Selection Translate|鼠标 长按 右键 中键 快捷键 alt+q|core|general
sync_dir|本地网盘与 Git 同步目录|Local Sync Folder|多设备 差异 快照 回退 onedrive nutstore diff snapshot rollback|core|general
backup|脱敏配置备份与迁移|Config Backup & Restore|导出 导入 json export import|core|general
theme|主题配色（浅色 / 深色 / 午夜）|Theme Preset|暗色 外观 light dark midnight|core|appearance
font|界面与结果字体预设|Font Family & Presets|思源 鸿蒙 文楷 更纱 正黑 typography|core|appearance
font_size|标题字号与字重粗细|Font Size & Weight|大小 排版 bold|core|appearance
win_size|启动器窗口宽度与行数|Window Width & Max Rows|尺寸 高度 预览宽度 resize|core|appearance
win_pos|窗口位置记忆与重置居中|Window Position & Center Reset|坐标|core|appearance
app_dirs|自定义应用与文档扫描目录|Custom App Scan Folders|文件夹 添加索引 directory|search|indexing
app_depth|目录扫描深度与桌面整理|Folder Scan Depth & Organizers|层数 deskbox pecofence|search|indexing
ev_limits|Everything 文件混排条数|Everything Result Limits|检索 数量|search|indexing
ev_filter|Everything 默认排除与过滤语法|Everything Exclusions & Filter Syntax|忽略 tmp log node_modules exclude|search|indexing
custom_tabs|自定义搜索筛选标签 (@code)|Custom Filter Tabs (@pdf)|过滤 分类 后缀 extension|search|indexing
web_search|快捷网页搜索前缀 (g / gh)|Quick Web Search Prefixes|引擎 网址 url google bing github baidu|search|web
hk_hub|全局快捷键总览与修改|Unified Global Hotkey Hub|热键 绑定 shortcut bind|hotkeys
hk_plugins|插件全局快捷键（截图 / 贴图 / 剪贴板 / 翻译）|Plugin Global Hotkeys|热键 录屏 f1 f3 alt+s alt+c alt+v alt+t capture pin clipboard translate|hotkeys
hk_capture_tools|截图画布标注工具快捷键|In-Capture Tool Hotkeys|矩形 箭头 马赛克 长截图 shift+c canvas|hotkeys
hk_fullscreen|全屏游戏与视频自动避让|Fullscreen Game & Video Auto-Yield|热键 免打扰 yield suspend|hotkeys
hk_remote|远程桌面与应用热键避让名单|Remote Desktop & App Yield List|排除 远控 rustdesk mstsc parsec todesk anydesk raylink exclude|hotkeys
hk_host_toggle|远控本机/远端热键切换键|Remote/Local Host Toggle Key|任务栏 ctrl+alt+space|hotkeys
hk_diag|高级热键冲突诊断与占用矩阵|Hotkey Conflict Diagnostics & Matrix|接管 探测 conflict rescue probe|hotkeys
flows|动作工作流管道与热键|Action Workflows & Shortcuts|自动化 试跑 场景模板 cleanpaste flow pipeline template|flows|flows
snippets|快捷短语与文本模板 (snip)|Quick Snippets & Templates|代码片段 日期 变量 uuid|flows|snippets
mcp|MCP 外部工具服务配置|MCP Tool Services|AI 连通 filesystem github sqlite probe|flows|mcp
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
  'plugins:installed': ['已装插件', 'Plugins'],
  'plugins:store': ['插件市场', 'Store'],
  'system:updates': ['更新', 'Updates'],
  'system:logs': ['日志', 'Logs'],
};

export function formatSearchHitPath(entry: Pick<SettingSearchEntry, 'tab' | 'sub'>, lang: 'zh' | 'en' = 'zh'): string {
  const pair = TAB_LABELS[entry.sub ? `${entry.tab}:${entry.sub}` : entry.tab] || TAB_LABELS[entry.tab] || [entry.tab, entry.tab];
  return lang === 'en' ? pair[1] : pair[0];
}

export function searchSettingsEntries(query: string, limit = 8): SettingSearchEntry[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const terms = q.split(/\s+/).filter(Boolean);
  const scored: Array<{ item: SettingSearchEntry; score: number }> = [];
  for (const item of SETTINGS_SEARCH_INDEX) {
    const title = `${item.zh} ${item.en}`.toLowerCase();
    const hay = `${title} ${item.kw.toLowerCase()}`;
    if (!terms.every((t) => hay.includes(t))) continue;
    scored.push({ item, score: title.includes(q) ? 2 : terms.every((t) => title.includes(t)) ? 1 : 0 });
  }
  scored.sort((a, b) => b.score - a.score);
  return scored.slice(0, limit).map((s) => s.item);
}
