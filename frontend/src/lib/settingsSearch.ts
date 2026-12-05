export interface SettingSearchEntry {
  id: string;
  zh: string;
  en: string;
  kw: string;
  tab: 'core' | 'search' | 'hotkeys' | 'flows' | 'plugins' | 'system';
  sub?: string;
  pluginId?: string;
}

const RAW_INDEX: readonly [string, string, string, string, SettingSearchEntry['tab'], string?, string?][] = [
  ['lang', '界面语言 · 启动 · 休眠与同步', 'Language, Startup, Hibernate & Sync', '语言 启动 休眠 同步 backup language autostart sync', 'core', 'general'],
  ['super_panel', '超级面板（快捷唤起 · 选中文本快捷翻译 Alt+Q）', 'Super Panel (Shortcut / Mouse & Instant Translate)', '超级面板 super panel 快捷键 alt+q 鼠标 中键 右键 长按 划词 翻译 middle right hold', 'core', 'general'],
  ['theme', '主题配色 · 字体排版 · 窗口尺寸', 'Theme, Typography & Window Size', '主题 浅色 深色 午夜 字体 字重 粗细 大小 排版 宽度 行数 预览 theme font weight size typography width', 'core', 'appearance'],
  ['apps', '应用目录扫描 · Everything 检索深度', 'App Folders, Depth & Everything Rules', '目录 扫描 深度 deskbox everything 排除 app', 'search', 'indexing'],
  ['filters', '自定义搜索分组筛选标签 (@pdf / @code)', 'Custom Search Filter Tabs (@pdf / @code)', '筛选 标签 分组 扩展 filter tab custom', 'search', 'indexing'],
  ['web', '快捷网页搜索前缀 (g / gh / bd)', 'Quick Web Search Prefixes', '网页 搜索 前缀 url google github baidu web', 'search', 'web'],
  ['hotkeys', '全局热键冲突检测与抓现行修复', 'Global Hotkey Conflicts & Culprit Probe', '热键 冲突 接管 避让 全屏 抓现行 hotkey doctor', 'hotkeys'],
  ['flows', '轻量工作流管道 (cleanpaste / shottr / aisum)', 'Declarative Action Flows (flows.toml)', '工作流 管道 ai ollama flow cleanpaste shottr aisum', 'flows', 'flows'],
  ['snippets', '快捷短语与代码片段 (snippets.toml / snip)', 'Quick Snippets & Templates (snippets.toml)', '短语 模板 片段 snip snippets date uuid', 'flows', 'snippets'],
  ['clip', '剪贴板插件（热键 / 历史上限 / 隐私黑名单）', 'Clipboard Plugin (Hotkey, SQLite & Blocklist)', '剪贴板 复制 历史 隐私 黑名单 图片 clipboard alt+v', 'plugins', 'installed', 'dev.tomoyo.clipboard'],
  ['tr', '多源翻译插件（DeepL / OpenAI / Ollama 密钥）', 'Translator Plugin (Engines & API Keys)', '翻译 划词 密钥 deepl openai ollama translate alt+t', 'plugins', 'installed', 'dev.tomoyo.translate'],
  ['cap', '截图与贴图插件（热键 / 透明度 / 小工具键）', 'Screenshot & Pin Plugin (Opacity & Canvas Keys)', '截图 贴图 透明度 取色 长截图 小工具 快捷键 capture pin f3 f1', 'plugins', 'installed', 'dev.tomoyo.capture'],
  ['ocr', '离线 OCR 插件（语言 / 热键 / 空格清洗）', 'Offline WinRT OCR Plugin Settings', 'ocr 识字 离线 识别 语言', 'plugins', 'installed', 'dev.tomoyo.ocr'],
  ['notes', '本地 Markdown 备忘录插件（目录与热键）', 'Local Markdown Notes Plugin Settings', '备忘录 笔记 markdown note memo', 'plugins', 'installed', 'dev.tomoyo.notes'],
  ['winlayout', '窗口分屏布局与上下文 (WinLayout)', 'Window Tiling Layouts & Context (WinLayout)', '窗口 布局 分屏 居中 置顶 winlayout layout left right center', 'plugins', 'installed', 'dev.tomoyo.winlayout'],
  ['ai', '本地 AI 助手与 MCP 桥接 (Ollama / 语义检索)', 'Local AI & MCP Bridge (Ollama / Semantic)', 'ai ask mcp ollama openai 语义 检索 sum fix regex', 'plugins', 'installed', 'dev.tomoyo.ai'],
  ['store', '开源插件市场（校验下载外部插件）', 'Plugin Store & Registry Catalog', '插件 商店 市场 清单 下载 store install', 'plugins', 'store'],
  ['updates', '检查更新与一键校验升级', 'Check Updates & One-Click Upgrade', '更新 版本 升级 github sha256 update', 'system', 'updates'],
  ['logs', '诊断与日志（主进程 / WebView / 升级日志）', 'Diagnostics, Crash & Update Logs', '日志 崩溃 升级 报错 诊断 log crash update.log', 'system', 'logs'],
];

export const SETTINGS_SEARCH_INDEX: SettingSearchEntry[] = RAW_INDEX.map(
  ([id, zh, en, kw, tab, sub, pluginId]) => ({ id, zh, en, kw, tab, sub, pluginId })
);

export function searchSettingsEntries(query: string): SettingSearchEntry[] {
  const q = query.trim().toLowerCase();
  if (!q) return [];
  const terms = q.split(/\s+/).filter(Boolean);
  return SETTINGS_SEARCH_INDEX.filter((item) => {
    const hay = `${item.zh} ${item.en} ${item.kw}`.toLowerCase();
    return terms.every((t) => hay.includes(t));
  }).slice(0, 6);
}
