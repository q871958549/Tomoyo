# Tomoyo v4.3.0

[Windows / Linux / macOS 下载](https://github.com/q871958549/Tomoyo/releases/tag/v4.3.0) · [本版变更](https://github.com/q871958549/Tomoyo/compare/v4.2.0...v4.3.0)

## 知识待办闭环、MCP 短驻热池、条件工作流与三端发版合龙

- **主框直勾待办与超级面板追记今日速记**：知识中枢新增 `hub #todo` 子视图与备忘卡片一键勾选动作，直连 `official-notes` 原子翻转 `- [ ]` / `- [x]` 并即时刷新索引；Win/Linux 超级面板选中文本新增一键「追记今日速记」（`append_daily`），免开窗落盘至 `YYYY-MM-DD.md`（支持 `#标签` 与 `[[双链]]`）。
- **MCP 60 秒短驻热池与本机配置一键发现**：新增 `tomoyo-core::mcp_pool`（最多保留 4 个已握手会话，空闲 60 秒自动回收并退出守护线程，闲置仍维持 `0 MB` / `0` 线程），连调工具跳过冷启动；设置中心「工作流 → MCP」支持一键扫描导入 Cursor / Windsurf / Antigravity / Claude 本地 STDIO MCP 配置。
- **条件分支工作流（`if_regex` / `else_branch`）与干跑高亮**：新增正则条件步骤、`Else` 分支（支持分隔下一步或内联模板替换）及 `!` 关键词/正则取反，内置第 10 个场景模板 `tpl_smart_clip_route`（链接转 Markdown / 文本合并单行并兜底）；设置中心干跑与 CLI 干跑同步高亮 `✓` 命中、`⏭` 跳过与 `🛡` 兜底状态。
- **主包瘦身至 5.01 MB、前端压缩 `-45%` 与用户守护自愈**：移除生产构建 `wasmi` `wat` 特性并启用尺寸优化与去展开表，主程序降至 **`5.01 MB`**；`frontend/` 接入构建期同步 RFC 1951 deflate 压缩，`settings.html` 由 `293.8 KB` 压至 **`160.0 KB`**（−45.5%）；Linux 安装与 `.deb`/Tarball 接入原子替换与 `systemd --user` 守护服务（`Restart=on-failure`，`RestartSec=300ms`）。
- **纯 Wayland `evdev` 与 Portal 配置入口、macOS ARM64 发版流水线**：新增免 X11 `/dev/input/event*` 输入辅助后端与 `OpenWaylandShortcutConfig`；补齐 `tomoyo-macos` 原生 `NSStatusItem` 启动器、权限弹窗、`Tomoyo-v4.3.0-macos-arm64.dmg` 打包与 Homebrew Cask 清单同步（共 9 份清单），并接入 `ci.yml` / `release.yml` 五端全自动构建发布。
- **跨版本资产兼容测试集与 `--repair-assets` 体检自愈**：新增 `asset_schema_compat` 集成测试覆盖 `v3.2`–`v4.3` 配置/工作流/MCP/Markdown 资产兼容；`tomoyo-cli doctor` 增加 `notes/*.md` 与回滚快照审计，并支持 `--repair-assets` 无损备份 `.corrupt-*.bak` 后自动修复损坏 TOML。

## English Summary (v4.3.0)

- **Knowledge Hub Inline Todos & Super Panel Daily Capture**: Added `hub #todo` and note-card quick actions to atomically toggle `- [ ]` / `- [x]` checkboxes via `official-notes`, plus one-click **Append Daily** directly in Windows and Linux Super Panels.
- **MCP 60 s Idle-Reaped Warm Pool & Local Discovery**: Pooled up to 4 initialized STDIO MCP sessions with automatic 60 s idle eviction (`0 MB` / `0` threads idle) and transparent retry, plus one-click import from local Cursor/Windsurf/Antigravity/Claude configs in Settings.
- **Conditional Branching Flows & Dry-Run Trace**: Added `IfRegex`, `ElseBranch`, and `!` negation with the 10th scenario template `tpl_smart_clip_route` (URL -> Markdown / text cleanup with fallback) and status-tagged dry-run traces in Settings and CLI.
- **Slimmer Bundles, Linux Self-Healing & macOS ARM64 Releases**: Cut `tomoyo` to **`5.01 MB`** and `settings.html` to **`160.0 KB`** (`-45.5%` deflate packing), shipped atomic Linux upgrades under `systemd --user` (`300 ms` auto-respawn), pure-Wayland `evdev` + Portal shortcut config, automated `Tomoyo-v4.3.0-macos-arm64.dmg` + Homebrew Cask sync (9 manifests), and `tomoyo-cli doctor --repair-assets` with cross-version schema tests.

---

# Tomoyo v4.2.0

[Windows 与 Linux 下载](https://github.com/q871958549/Tomoyo/releases/tag/v4.2.0) · [本版变更](https://github.com/q871958549/Tomoyo/compare/v4.1.1...v4.2.0)

## 零门槛脚本管家、结构化 OCR、多渠道分发与容量减重

- **可视化脚本管家与 8 款官方精选脚本**：设置中心「工作流 → 脚本命令」支持零命令行浏览并一键启用 Git 分支、Docker/Podman 容器、PipeWire/PulseAudio 音频输出、JWT 离线解码、局域网 IP、哈希计算、Windows IP/端口等零依赖单文件脚本，支持启用/停用切换（`.disabled` 重命名）、新建与编辑；新增 `tomoyo-core::script_meta` 复用解析与 `tomoyo-cli script new|check`。
- **结构化 OCR 导出与报错 AI 诊断闭环**：`OcrApp` 新增表格转 GFM Markdown / CSV、公式转 LaTeX、报错堆栈代码块识别及一键联动 `dev.tomoyo.ai`（`ai diag`），并内置第 6 个工作流场景模板 `tpl_shot_err_diag`。
- **混合缩放多屏硬化与无头 Wayland CI 门禁**：加固异构 DPI 多屏贴图逻辑坐标钳制，补齐 Niri / COSMIC 合成器识别与 `tomoyo-cli doctor` 体检项，新增隔离 Weston 无头 Wayland 冒烟 CI 门禁。
- **多渠道安装包与一键发版脚本**：补齐零 root `.deb`（`amd64`/`arm64`）、Nix Flake、AUR `tomoyo-launcher-bin`、Winget/Scoop 清单统一校验脚本（`sync-package-manifests.mjs`）及可选 SignPath 签名钩子；新增 `scripts/prepare-release.mjs`（支持 `--dry-run` 预演切版 `v4.2.0`），并将 `templates/script-commands/` 全量打包进 Tarball、`.deb` 与 Windows 发行包。
- **预防性微内核瘦身与 debt 棘轮收紧**：移除 `tracing-subscriber` `env-filter`（消除 `regex-automata` / `nu-ansi-term`），为 AI/OCR 叶插件启用 `opt-level = "z"`；`frontend/` 启用短 Svelte CSS hash、静态专用类压缩并清理未用图标；将全仓 `>380` 行软水位棘轮收紧至 **`0`**（全仓 `0` 个热点文件）。
- **脚本融流、按需输入增强与 Wayland 深化**：新增 `FlowStepKind::RunScript`、`@tomoyo.super_panel` 超级面板钉选（`⚡`）、可按需启停的独立 `--input-assist` 子进程（默认 `0` 钩子/`0 MB`；支持 `;;kw` 短语自动展开、Wayland `wl-copy`/`wtype`/`ydotool` 原生输入与全屏/远控避让）；完善 KWin / Hyprland / Sway 贴图置顶与几何规则，并在 `tomoyo-cli doctor` 增加 Wayland 就绪矩阵。
- **统一本地知识中枢与零依赖正则流**：内置 `hub` / `mem` 毫秒级联查（聚合本地备忘、置顶/带标签剪贴板、片段与工作流，`0 KB` SQLite 膨胀，全局 `>=3` 字高置信召回 Top-3）；新增零依赖有界 ReDoS 安全正则引擎 `mini_regex` 与 `FlowStepKind::RegexReplace`（内置第 8 个模板 `tpl_clip_extract_id`）；并启用 GitHub Actions 云端版本号驱动全自动发版与 SHA-256 清单回写。

## 主窗预览、贴图、性能与工作台一致性

- **搜索分类与零跳动预览**：新增 4 类搜索视觉语法与微分组标题，应用补齐纯内存富卡片预览，异步文件/图片预览加载期间保持占位，消除分栏宽度与高度跳动，修复 Linux 切换结果未同步高度问题。
- **贴图与截图交互**：新增柔和环境阴影与 `Ctrl+Shift+Z` 恢复已关闭贴图（含 `WM_CLOSE`），多张贴图自动跟随鼠标并按 `(+28, +28)` 错位平铺；截图遮罩按 `Esc` 改为逐层退回，贴图保存补齐反馈提示，长截图钩子补齐修饰键守卫并隐藏边框。
- **性能与远控韧性**：Everything IPC 修复双倍超时并切换 `SMTO_ABORTIFHUNG`、全局短词收敛至 `220ms` 预算与分级冷却；剪贴板启用 `PRAGMA user_version` 门控迁移、推迟启动 GC 与无过滤内存直返；远控 `rdpclip.exe` 读取移出 UI 线程并延长非阻塞退避。
- **翻译备用引擎与工作台**：MyMemory 改为按 `420` 字节分块、拦截配额/警告伪译文、引入 `7.5s` 总预算并支持有道词典回退；五大工作台统一快捷键提示，`ClipboardApp` 支持 `Ctrl+Enter` 贴回原窗（含图片/文件），`TranslatorApp` 支持失焦全局粘贴与侧栏上下键回车载入，`NotesApp` 编辑态隐藏 `Del` 提示并支持空搜索单次 `Esc` 关闭。

## English Summary (v4.2.0)

- **Visual Script Manager, Script Flows & Super Panel**: Manage zero-daemon `.sh`/`.py`/`.ps1` scripts under **Settings -> Flows -> Scripts** with 8 curated presets, `FlowStepKind::RunScript`, and `@tomoyo.super_panel` (`⚡`) Super Panel pinning.
- **Opt-In Input Assist & Deepened Wayland Support**: Isolated `--input-assist` subprocess (`0` hooks / `0 MB` when disabled) with snippet auto-expansion, Wayland `wl-copy`/`wtype`/`ydotool` injection, fullscreen/remote avoidance, KWin/Hyprland/Sway Pin rules, and `tomoyo-cli doctor` Wayland readiness matrix.
- **Local Knowledge Hub, Zero-Dep Regex Flows & Cloud Auto-Release**: Added SQLite-free `hub`/`mem` cross-search (Notes + Pinned/Tagged Clips + Snippets + Flows), bounded pure-Rust `FlowStepKind::RegexReplace` (`tpl_clip_extract_id`), `0` `>380`-line hotspots, and zero-touch GitHub Actions version-bump auto-release with automatic SHA-256 manifest writeback.

---

# Tomoyo v4.1.1

[Windows 与 Linux 下载](https://github.com/q871958549/Tomoyo/releases/tag/v4.1.1) · [本版变更](https://github.com/q871958549/Tomoyo/compare/v4.1.0...v4.1.1)

## 贴图与文字识别

| 操作 | 效果 |
|---|---|
| 拖动贴图，按 `M` | 默认拖动窗口。缩成迷你图后再按一次可恢复 |
| 普通模式下双击 | 关闭贴图。处于文字划选模式时，双击可选词 |
| 按 `T` 或按住 `Shift` 拖选 | 在贴图里选择文字，按 `Ctrl+C` 复制所选内容 |
| 按 `Shift+O` | 识别并复制整张图的文字，无需打开审校窗口 |
| 未选文字时按 `Ctrl+C` 或 `Ctrl+Shift+C` | 分别复制原图或当前缩放视野 |

滚轮连续缩放时合并更新。改进了字符边界与选择范围，精度取决于识别引擎和原图清晰度。Linux 版修复了灰度 PNG 识别模块的编译错误，并允许 GTK 贴图调整窗口大小。全屏截图选区仍保持固定。

## Image pins and OCR

Image pins now favor dragging. Press `M` to toggle thumbnail mode and double-click in normal mode to close. Use `T` or hold `Shift` and drag to select text. `Ctrl+C` copies the selection or the original image. `Ctrl+Shift+C` copies the current view. `Shift+O` recognizes and copies all text without opening the OCR editor.

This release improves character bounds and coalesces rapid zoom updates. It also fixes grayscale PNG compilation on Linux and allows GTK image pins to resize independently of the full-screen capture overlay.

---

## Previous release · Tomoyo v4.1.0

[Download for Windows and Linux](https://github.com/q871958549/Tomoyo/releases/tag/v4.1.0) · [Changes since v4.0.1](https://github.com/q871958549/Tomoyo/compare/v4.0.1...v4.1.0)

## Changes to try first

| Task | What to try | Expected result |
|---|---|---|
| P0 · Translate a capture | Add **Capture text and open translator** and run `flow shotzh`. Cancel once, then capture a different line. | Cancel leaves the clipboard alone. Choose the source or translated text explicitly. Old stock templates get the corrected description. Custom steps after capture and translate are skipped because the translator now takes over. |
| P0 · Copy after translation | Press `Ctrl+Shift+Enter`, then copy something elsewhere while waiting. | The preferred engine's result stays available. A newer clipboard entry wins. A failed write leaves a retry action. The one-time copy request is opt-in. |
| P0 · Find a setting | Search for a current binding, “截图快捷键”, “远控截图” or “快捷键冲突”. | Enter opens the matching section, scrolls to the control and focuses it. Editing requires a separate action. |
| P1 · Use remote shortcuts | Open the tray during a session. Switch local handling with the configured key (default `Ctrl+Alt+Space`) or capture locally once. | The tray describes what this computer intercepts. Verify actual delivery at the second computer separately. |
| P1 · Recover a long capture | Scroll in either direction along the selected axis. Try a jump with too little overlap. | Check pixel growth, the last join and recovery instructions. A lost stream has a separate reconnect action. Right-click one tool in More to keep it on the compact toolbar. |
| P2 · Continue from a result | Select text, try a launcher result or open OCR. | Translation and plain-text copy keep their order when enabled. The launcher identifies the Enter action. Send OCR text to translation or save text directly to Notes. |
| P2 · Inspect a workflow | Open the gallery, preview a sample and review its effects before adding it. | Examples use sample input. Check data sent to a service, clipboard changes and paste actions before running the workflow. |

### Reliability and compatibility

- Standalone captures on Wayland keep a small paste window open when neither Tomoyo nor `wl-copy` can hold the image and GTK has no clipboard persistence. Switch to the destination and paste before closing it, or save the image from that window.
- Capture and OCR hand text to the intended translator window through a bounded private pipe. Concurrent launches keep separate input.
- Linux plugin children remain available when a short-lived request thread exits. Translation and Notes use the configured data directory in isolated installations.
- Protocol v3 continues to serve plugins. Upgrade the desktop host and bundled workbenches together for clipboard acknowledgments and note saving.

## Highlights Since `v4.0.1`

### 1. Linux Release Tarball Unpack-Install Fix & E2E Smoke Gate
- Fixed clean-directory tarball installation so `scripts/install-local.sh` seamlessly detects unpacked root binaries (`./tomoyo`, `./tomoyo-capture`, `./tomoyo-webview-host`, `./tomoyo-cli`, and 11 official plugin binaries), `VERSION`, and `assets/tomoyo-icon-transparent.png` without requiring a Cargo workspace or `target/release/`.
- Added `scripts/gen-linux-tarball.sh <tag> <arch> <out.tar.gz> --verify`, enforced in both CI (`ci.yml`) and release pipelines (`release.yml`) for `x86_64` and `arm64` clean-unpack verification.

### 2. High-refresh Wayland capture, original pixels and scroll capture
- **Wayland overlay and font cache**. Declared full-surface `wl_surface_set_opaque_region` on GTK3 Wayland fullscreen capture overlays (`realize` / `configure-event` / `size-allocate`), synchronized damage redraws with the GTK frame clock, and cached `PangoFontDescription` handles in an 8-slot UI-thread table to eliminate per-frame compositor blending and font allocation overhead.
- **Linux & Windows Scroll Capture Overhaul**: Built a 30Hz sequential stitcher worker with live docked preview, anti-self-capture handle masking, blank-portal output rejection, interrupted-stream recovery, and `RemoteDesktop` / `XTest` / Win32 wheel auto-scroll stabilization across sparse pages and sticky headers.
- **Master-Pixel Fidelity & Viewport Pin Window**: Enforced zero-loss master-pixel decoding (`check_hygiene.mjs` literal-resize gate) and upgraded Pin windows with a true viewport for tall screenshots, cursor-anchored `Ctrl+Wheel` zoom (snapping pixel-exact at `100%`), `Alt+Wheel` opacity dimming, and global boss-key toggle.

### 3. Remote / Local Dual-State Hotkey Context Machine
- Introduced a focus-driven dual-state (`LocalHost` / `RemoteYield`) hotkey context state machine across Windows (Win32 + WTS session recovery) and Linux (X11 / KDE Wayland) that automatically yields conflicting global shortcuts when remote desktop clients (e.g., RustDesk, RDP, Parsec, Sunshine/Moonlight) hold foreground focus.
- Added instant host-toggle hotkey support, taskbar restore recovery, and remote-capture overlay visibility fixes (removing `CS_DROPSHADOW` and gating `WDA_EXCLUDEFROMCAPTURE` only on self-overlap).

### 4. Usability changes Across Capture, Launcher & Settings
- **Capture**: Slimmed the screenshot annotation toolbar with a progressive `More` fold, intent-first 3px deadzone drawing, direct arrow-bend handles, and a unified 2-row bilingual Win/Linux scroll-capture HUD.
- **Launcher & Super Panel**: Added dynamic contextual footer shortcut hints, scenario-grouped Command Hub discovery, asynchronous plugin action execution, and shared Win/Linux Super Panel inline translation & pinned Flows.
- **Settings**: Added global instant search across all tabs, a unified Hotkey Hub with live conflict probing, and progressive disclosure for advanced options.

### 5. Five Standalone Workbenches UX Unification
- Unified **Clipboard**, **Translator**, **Notes**, **OCR**, and **Image Merge** around a shared bilingual (`zh` / `en`) keyboard-first `WorkbenchFooter` that dynamically displays 2–4 valid shortcuts for the active state (empty, populated, filtered, or drawer-open).
- Standardized `/` and `Ctrl+F` search focus in Clipboard and Notes, progressive `Esc` layer unpeeling (closing menus, drawers, filters, and zoom stages before exiting), calm single-line empty states free of internal RPC/YAML jargon, and clean disclosures for secondary tools.

### 6. One-Click Workflow Scenario Templates (`Flows 3.5`)
- Added an instant bilingual **One-Click Scenario Templates** gallery in `FlowsTab` with 5 pre-wired, collision-safe workflows backed 1:1 by Rust `FlowStepKind` variants and saved via `save_flows` after confirmation.
  1. **Capture text and open translator** (`tpl_shot_ocr_zh`)
  2. **Selection → Translate → Copy** (`tpl_sel_tr_clip`)
  3. **Clipboard URL → Markdown Link** (`tpl_clip_md_link`)
  4. **Clipboard Whitespace & Line Cleanup** (`tpl_clip_clean`)
  5. **UUID & Timestamp Quick Generator** (`tpl_uuid_ts`)

### 7. Multi-Device Sync Diff Preview & 5-Snapshot Rollback
- Added automatic bounded configuration snapshots (`<data_dir>/backups/config-<unix_ms>.toml`, retaining the latest 5 snapshots) prior to `set_sync_dir`, `pull_shared_config`, and `push_shared_config`.
- Added 7-section `preview_sync_diff` inspection and path-traversal-guarded `restore_config_snapshot` rollback in `GeneralTab`, wired symmetrically end-to-end (`preview_sync` → `sync_preview_ready`, `restore_sync_snapshot` → `sync_snapshot_restored` + live host reload).

---

## Verification and known limits

- The [tested code](https://github.com/q871958549/Tomoyo/actions/runs/52123112905) passed all five platform checks. The Linux tarball was unpacked and installed in a clean directory.
- In an isolated KDE Wayland session, manual scrolling, automatic scrolling and reconnecting after cancelling automatic control produced identical 730 × 1466 images.
- Remote shortcut tests covered local registration with a simulated remote window. Check delivery on the other computer separately. Windows desktop interactions and physical monitors with mixed scaling still need field testing.
