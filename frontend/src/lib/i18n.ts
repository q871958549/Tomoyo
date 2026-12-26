export type Lang = 'zh' | 'en';

export const OFFICIAL_REPO = 'q871958549/Tomoyo';

// Compact pipe-delimited table keeps single-file WebView bundle lean.
const TABLE = `brand_sub|设置中心 · 按需运行|Settings · On-Demand
nav_core|常规与外观|Core & Appearance
nav_search|搜索与网页|Search & Web
nav_hotkeys|热键治理|Hotkey Center
nav_flows|轻量工作流|Action Flows
nav_plugins|插件中心|Plugins Center
nav_system|更新与诊断|Updates & Logs
nav_general|常规设置|General
nav_appearance|外观与窗口|Appearance
nav_web|快捷网页搜索|Web Searches
nav_store|插件市场|Plugin Catalog
nav_logs|诊断与日志|Diagnostics & Logs
nav_updates|检查更新与关于|Updates & About
search_settings_ph|搜索设置项 / 插件 / 热键…|Search settings / plugins / keys…
sidebar_foot|修改自动校验保存，关闭即释放界面内存。|Auto-saves live; frees UI memory on close.
h_general|常规设置|General
lead_general|语言、主呼出键、开机自启、超级面板与本地同步备份。|Language, launcher shortcut, login autostart, Super Panel & sync.
lbl_lang|界面语言|Display Language
desc_lang|简体中文与英文即时切换|Switch between Chinese and English instantly
lbl_hotkey|全局呼出快捷键|Global Summon Hotkey
desc_hotkey|点击按键录入（支持 F1–F12 / PrintScreen 及组合键）|Click to press shortcut (F1–F12 / PrintScreen or combos)
lbl_autostart|开机静默自启|Launch at Login
desc_autostart|登录系统时以托盘静默常驻启动|Starts silently in the system tray at login
lbl_hibernate|隐藏后自动休眠延迟|Auto-Hibernate Delay
desc_hibernate|超时自动释放缓存并回收空闲内存|Releases caches & trims idle RAM when hidden
lbl_autopreview|自动显示右侧预览面板 (Ctrl+P)|Auto-Show Preview Pane (Ctrl+P)
desc_autopreview|选中文件或剪贴板条目时自动展开预览|Expands preview pane for files & clipboard items
lbl_filter_bar|显示搜索结果分组筛选栏 (Ctrl+Tab)|Show Group Filter Bar (Ctrl+Tab)
desc_filter_bar|按分类与自定义 @标签 快速过滤结果|Filter results by built-in categories & custom @tags
h_appearance|外观与窗口尺寸|Appearance & Window
lead_appearance|主题配色、字体排版与启动器窗口尺寸实时同步。|Themes, typography, and window dimensions synced live.
lbl_theme|主题预设|Theme Preset
thm_light|浅色 Light|Light
thm_light_d|清爽明亮浅灰底色|Clean daylight surface
thm_dark|深色 Dark|Dark
thm_dark_d|低反光高对比深灰|Low-glare dark surface
thm_mid|午夜蓝 Midnight|Midnight
thm_mid_d|深靛蓝沉浸配色|Cool deep-indigo palette
lbl_width|主列表宽度|Main List Width
desc_width|也可拖拽主窗口左右边缘调节|Also resizable by dragging left/right edges
lbl_rows|最大可见结果行数|Max Visible Rows
desc_rows|也可拖拽主窗口上下边缘调节|Also resizable by dragging top/bottom edges
lbl_preview_w|右侧预览区宽度|Preview Pane Width
desc_preview_w|也可拖拽主窗口中间分割线调节|Also resizable via center divider
lbl_pos|窗口位置记忆|Window Position Memory
pos_auto|当前自动居中（拖拽顶栏/底栏移动后自动记忆）|Auto-centered (drag launcher bar to reposition)
btn_reset_pos|重置居中位置|Reset to Center
h_search|应用扫描、搜索标签与 Everything|Apps, Filter Tabs & Everything
lead_search|管理应用扫描目录、Everything 文件过滤与自定义分类标签。|Configure scan folders, Everything filters & custom tabs.
lbl_apps_org|自动识别桌面整理软件目录|Auto-Detect Desktop Organizers
desc_apps_org|扫描 DeskBox / PecoFence 等托管的快捷方式|Indexes shortcuts hosted by DeskBox / PecoFence
lbl_apps_depth|自定义目录扫描深度|Custom Folder Scan Depth
desc_apps_depth|1–12 层递归扫描（自动跳过 node_modules / .git / target）|1–12 levels recursion (skips node_modules / .git / target)
lbl_apps_dirs|自定义应用与文档扫描目录|Custom App & Document Folders
desc_apps_dirs|索引目录内的便携工具、子目录与常用文档|Indexes portable tools, subfolders & documents
btn_browse_dir|浏览添加目录…|Add Folder…
dirs_empty|尚未添加自定义目录，可点右侧按钮选择文件夹|No custom folders added yet
lbl_ev_global|全局搜索混排 Everything 条数|Everything Global Merge Limit
desc_ev_global|直接搜索时融合展示的文件条数（0 为关闭）|Files mixed into global search (0 disables)
lbl_ev_ded|专属文件模式 (f / ev) 最大条数|Dedicated File Mode (f / ev) Limit
desc_ev_ded|限定 10–50 条以保持流畅滚动|Bounded to 10–50 results for smooth scrolling
lbl_ev_filter|Everything 默认排除规则|Everything Default Exclusions
desc_ev_filter|点击常用排除标签一键生效，高级语法可按需展开|Click preset chips to exclude noise folders or temp files
ev_filter_none|当前未启用额外排除规则|No extra exclusion filters active
h_web|快捷网页搜索|Quick Web Searches
lead_web|输入「关键词 + 空格 + 搜索词」直达网页（URL 需含 {q}）。|Type "<keyword> <query>" to open URLs containing {q}.
web_preset_hint|可从预设快速添加或在下方编辑|Add from presets or edit rows below
web_preset_opt|+ 从预设添加引擎…|+ Add Preset…
th_kw|关键词|Keyword
th_name|名称|Name
th_url|URL 模板 (https://…{q}…)|URL Template (https://…{q}…)
h_store|插件市场|Plugin Catalog
btn_refresh_store|刷新清单|Refresh Catalog
perm_none|无敏感权限|No sensitive perms
lbl_cfg_path|配置文件位置 (config.toml)|Configuration File (config.toml)
btn_open_cfg|打开配置|Open File
lbl_plug_dir|用户插件目录|User Plugins Folder
btn_open_plug|打开目录|Open Folder
h_logs|诊断与日志溯源|Diagnostics & Logs
lead_logs|查看运行与升级日志，或一键复制脱敏诊断报告。|Inspect runtime logs or copy a desensitized diagnostic report.
btn_open_logs|打开日志目录|Open Logs Folder
btn_copy_diag|复制诊断报告|Copy Diagnostic Report
btn_refresh_logs|刷新|Refresh
btn_clear_logs|归档清理|Archive
log_main|主进程日志|Main Process
log_wv|WebView 日志|WebView Host
log_upd|更新日志|Updater Log
log_inno|安装日志|Installer Log
log_crash|崩溃快照|Crash Snapshot
log_err_only|仅 WARN/ERROR|WARN/ERROR only
h_updates|检查更新与关于 Tomoyo|Updates & About Tomoyo
lead_updates|直连 GitHub Releases 检查更新，支持缓存与免配额回退。|Checks GitHub Releases with cache & quota-free fallback.
about_desc|MIT / Apache-2.0 开源协议 · 原生低内存 Rust 启动器|MIT / Apache-2.0 Open Source · Native Low-Memory Rust Launcher
btn_github|GitHub 仓库|GitHub Repo
btn_check_upd|立即检查更新|Check Updates
lbl_upd_auto|启动时静默检查更新|Check Updates on Startup
desc_upd_auto|超过设定周期后后台轻量检查一次|Runs one background check once interval elapses
lbl_upd_interval|自动检查间隔|Auto-Check Interval
desc_upd_interval|两次后台检查的最小间隔|Minimum interval between background checks
lbl_upd_repo|更新源仓库|Update Repository
desc_upd_repo|默认官方源；自定义需符合 owner/repo|Defaults to official repo (owner/repo format)
btn_close|关闭 (Esc)|Close (Esc)
toast_ready|自动校验与实时同步已开启|Auto-save active · synced live
toast_saved|已保存并同步生效|Saved & synced live
del|移除|Remove
preset_opt|快捷预设|Presets
hk_off|已停用|Disabled
hk_ok|已生效|Active
hk_conflict|已被其他软件占用|Occupied by another app
rec_prompt|请按下快捷键 (Esc 取消)…|Press shortcut (Esc cancels)…
rec_need_mod|普通键需加 Ctrl/Alt/Win（F1–F12 可单键）|Add Ctrl/Alt/Win (F1–F12 allow single key)
h_hotkeys|全局热键治理中心|Global Hotkey Center
lead_hotkeys|集中管理全部全局快捷键、远控避让与冲突排查。|Manage all global shortcuts, app avoidance & conflict checks.
h_flows|动作工作流 (flow)|Action Workflows (flow)
lead_flows|串联剪贴板、截图、识字与翻译步骤，支持触发词或快捷键执行。|Chain clipboard, capture, OCR & translation steps.`;

const MAP: Record<string, [string, string]> = Object.fromEntries(
  TABLE.split('\n').map((line) => {
    const [k, zh, en] = line.split('|');
    return [k, [zh, en]];
  }),
);

export function tr(lang: Lang, key: string): string {
  const pair = MAP[key];
  return pair ? (lang === 'en' ? pair[1] : pair[0]) : key;
}
