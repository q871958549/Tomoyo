export type Lang = 'zh' | 'en';
export const OFFICIAL_REPO = 'q871958549/Tomoyo';

const TABLE = `brand_sub|设置中心 · 按需运行|Settings · On-Demand
nav_core|常规与外观|Core & Theme
nav_search|搜索与网页|Search & Web
nav_hotkeys|热键治理|Hotkey Center
nav_flows|轻量工作流|Action Flows
nav_plugins|插件中心|Plugins
nav_system|更新与诊断|Updates & Logs
nav_general|常规设置|General
nav_appearance|外观与窗口|Appearance
nav_web|快捷网页搜索|Web Searches
nav_store|插件市场|Plugin Catalog
nav_logs|诊断与日志|Diagnostics & Logs
nav_updates|检查更新与关于|Updates & About
sidebar_foot|修改自动保存，关闭释放界面内存。|Auto-saves live; frees RAM on close.
h_general|常规设置|General
lead_general|语言、主呼出键、自启、超级面板与同步备份。|Language, shortcut, autostart, Super Panel & sync.
lbl_lang|界面语言|Language
desc_lang|中英文即时切换|Switch Chinese / English live
lbl_hotkey|全局呼出快捷键|Global Summon Hotkey
desc_hotkey|点击录入组合键或 F1–F12|Click to record combo or F1–F12
lbl_autostart|开机静默自启|Launch at Login
desc_autostart|登录时托盘静默常驻|Start silently in tray at login
lbl_hibernate|隐藏后自动休眠延迟|Auto-Hibernate Delay
desc_hibernate|超时释放缓存回收空闲内存|Trim idle caches when hidden
lbl_autopreview|自动显示右侧预览面板 (Ctrl+P)|Auto-Show Preview (Ctrl+P)
desc_autopreview|选中文件或条目自动展开预览|Expand preview pane automatically
lbl_filter_bar|显示搜索结果分组筛选栏 (Ctrl+Tab)|Show Filter Bar (Ctrl+Tab)
desc_filter_bar|按分类与 @标签 过滤结果|Filter by categories & custom @tags
h_appearance|外观与窗口尺寸|Appearance & Window
lead_appearance|主题、字体排版与启动器尺寸实时同步。|Themes, typography & window geometry.
lbl_theme|主题预设|Theme Preset
thm_light|浅色 Light|Light
thm_light_d|清爽浅灰|Clean light
thm_dark|深色 Dark|Dark
thm_dark_d|低反光深灰|Low-glare dark
thm_mid|午夜蓝 Midnight|Midnight
thm_mid_d|深靛蓝配色|Deep indigo
lbl_width|主列表宽度|Main Width
desc_width|也可拖拽窗口左右边缘调节|Or drag window left/right edges
lbl_rows|最大可见结果行数|Max Rows
desc_rows|也可拖拽窗口上下边缘调节|Or drag top/bottom edges
lbl_preview_w|右侧预览区宽度|Preview Width
desc_preview_w|也可拖拽中间分割线调节|Or drag center divider
lbl_pos|窗口位置记忆|Window Position
pos_auto|当前自动居中（拖拽后自动记忆）|Auto-centered (drag to save)
btn_reset_pos|重置居中位置|Reset Center
h_search|应用扫描、搜索标签与 Everything|Apps, Filter Tabs & Everything
lead_search|应用目录、Everything 过滤与自定义标签。|Scan folders, Everything & custom tabs.
lbl_apps_org|自动识别桌面整理软件目录|Detect Desktop Organizers
desc_apps_org|索引 DeskBox / PecoFence 快捷方式|Index DeskBox / PecoFence shortcuts
lbl_apps_depth|自定义目录扫描深度|Folder Scan Depth
desc_apps_depth|1–12 层递归（自动跳过依赖缓存）|1–12 levels (skips build caches)
lbl_apps_dirs|自定义应用与文档扫描目录|Custom Scan Folders
desc_apps_dirs|索引目录内便携软件与常用文档|Index portable apps & documents
btn_browse_dir|浏览添加目录…|Add Folder…
dirs_empty|尚未添加自定义目录|No custom folders added
lbl_ev_global|全局搜索混排 Everything 条数|Everything Global Limit
desc_ev_global|直接搜索混排的文件数（0 关闭）|Files mixed into global search (0=off)
lbl_ev_ded|专属文件模式 (f / ev) 最大条数|File Mode (f / ev) Limit
desc_ev_ded|限定 10–50 条保持流畅|10–50 results for smooth scroll
lbl_ev_filter|Everything 默认排除规则|Everything Exclusions
desc_ev_filter|点击标签一键排除临时目录|Click chips to exclude noise folders
ev_filter_none|未启用额外排除规则|No extra exclusions active
h_web|快捷网页搜索|Quick Web Searches
lead_web|输入「关键词 + 空格 + 搜索词」直达（URL 含 {q}）。|Type "<kw> <query>" (URL needs {q}).
web_preset_hint|从预设添加或在下方编辑|Add preset or edit below
web_preset_opt|+ 从预设添加引擎…|+ Add Preset…
th_kw|关键词|Keyword
th_name|名称|Name
th_url|URL 模板 (https://…{q}…)|URL Template ({q})
h_store|插件市场|Plugin Catalog
btn_refresh_store|刷新清单|Refresh
perm_none|无敏感权限|No sensitive perms
lbl_cfg_path|配置文件位置 (config.toml)|Config File (config.toml)
btn_open_cfg|打开配置|Open File
lbl_plug_dir|用户插件目录|Plugins Folder
btn_open_plug|打开目录|Open Folder
h_logs|诊断与日志溯源|Diagnostics & Logs
lead_logs|查看运行日志或复制脱敏诊断报告。|Inspect logs or copy sanitized report.
btn_open_logs|打开日志目录|Logs Folder
btn_copy_diag|复制诊断报告|Copy Report
btn_refresh_logs|刷新|Refresh
btn_clear_logs|归档清理|Archive
log_main|主进程日志|Main
log_wv|WebView 日志|WebView
log_upd|更新日志|Updater
log_inno|安装日志|Installer
log_crash|崩溃快照|Crash
log_err_only|仅 WARN/ERROR|WARN/ERROR
h_updates|检查更新与关于 Tomoyo|Updates & About
lead_updates|直连 GitHub Releases 检查更新与免配额回退。|GitHub Releases updater with fallback.
about_desc|MIT / Apache-2.0 · 原生低内存 Rust 启动器|MIT / Apache-2.0 · Native Rust Launcher
btn_github|GitHub 仓库|GitHub
btn_check_upd|立即检查更新|Check Updates
lbl_upd_auto|启动时静默检查更新|Check on Startup
desc_upd_auto|超设定周期后台轻量检查|Background check after interval
lbl_upd_interval|自动检查间隔|Check Interval
desc_upd_interval|后台检查最小周期|Minimum check interval
lbl_upd_repo|更新源仓库|Repository
desc_upd_repo|默认官方源（owner/repo）|Official or owner/repo
btn_close|关闭 (Esc)|Close (Esc)
toast_ready|自动校验与实时同步已开启|Auto-save active
toast_saved|已保存并同步生效|Saved live
del|移除|Remove
preset_opt|快捷预设|Presets
hk_off|已停用|Disabled
hk_ok|已生效|Active
hk_conflict|已被其他软件占用|Conflict
rec_prompt|请按下快捷键 (Esc 取消)…|Press shortcut (Esc)…
rec_need_mod|需加 Ctrl/Alt/Win（F1–F12 可单键）|Add Ctrl/Alt/Win
h_hotkeys|全局热键治理中心|Global Hotkey Center
lead_hotkeys|集中管理全局快捷键、远控避让与冲突排查。|Manage shortcuts, app yield & conflicts.
h_flows|动作工作流 (flow)|Action Workflows (flow)
lead_flows|串联剪贴板、截图、识字与翻译步骤一键执行。|Chain clipboard, capture, OCR & translation.`;

const MAP: Record<string, [string, string]> = Object.fromEntries(
  TABLE.split('\n').map((l) => { const [k, zh, en] = l.split('|'); return [k, [zh, en]]; }),
);

export function tr(lang: Lang, key: string): string {
  const p = MAP[key];
  return p ? (lang === 'en' ? p[1] : p[0]) : key;
}
