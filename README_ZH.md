<p align="center">
  <img src="assets/tomoyo-wordmark.png" alt="Tomoyo Launcher" width="680" />
</p>

<p align="center">
  <strong>开源、极低内存占用的原生 Rust 桌面效率启动器与工具微内核（Windows &amp; Linux）</strong>
</p>

<p align="center">
  <a href="README.md">English</a> ·
  <a href="https://q871958549.github.io/Tomoyo/">文档站点</a> ·
  <a href="https://github.com/q871958549/Tomoyo/actions/workflows/ci.yml"><img src="https://github.com/q871958549/Tomoyo/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue.svg" alt="License" /></a>
  <img src="https://img.shields.io/badge/version-v4.3.0-7c6af7.svg" alt="Version v4.3.0" />
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20%7C%20Linux%20%7C%20macOS%20ARM64-1793D1.svg" alt="Windows, Linux & macOS ARM64" />
</p>

> **同名消歧说明：** **Tomoyo Launcher**（`github.com/q871958549/Tomoyo`）是一款面向 Windows 与 Linux 的开源用户态 Rust 桌面启动器与插件宿主，与 *TOMOYO Linux* 内核强制访问控制安全模块（`tomoyo-tools`）、`siglus_rs` 视觉小说引擎及 `AsterCass/Tomoyo` Kotlin Multiplatform 项目均无任何关联。

---

## v4.3.0 使用要点

[下载 v4.3.0](https://github.com/q871958549/Tomoyo/releases/tag/v4.3.0) · [更新说明](docs/RELEASE_NOTES_NEXT.md)

- **主框待办闭环、MCP 短驻热池与一键导入**：支持 `hub #todo` 直接勾选 Markdown 待办、超级面板一键追记今日速记；MCP 升级为 60 秒空闲回收热池（闲置 `0 MB`）并支持一键扫描导入本机 Cursor / Windsurf / Antigravity / Claude 配置。
- **条件分支工作流与干跑追踪**：新增 `if_regex`、`else_branch` 与 `!` 取反，内置智能剪贴板分流模板 `tpl_smart_clip_route`，干跑视图直观标注命中、跳过与兜底状态。
- **内核减重、用户守护自愈与苹果端自动发版**：主程序压至 **5.01 MB**、设置包压至 **160.0 KB**（−45.5%），Linux 接入 `systemd --user` 300ms 自愈重启，补齐纯 Wayland `evdev`/Portal 热键入口、`macos-arm64.dmg` 自动发版与 `doctor --repair-assets` 备份修复。

- 贴图默认可以拖动。按 `M` 切换迷你缩略图，普通模式下双击可关闭。
- 在图片贴图上按 `T` 进入划选文字模式，或按住 `Shift` 拖选。选中文字后按 `Ctrl+C` 复制。按 `Shift+O` 可直接识别并复制整张图的文字。
- 未选中文字时，`Ctrl+C` 复制原图，`Ctrl+Shift+C` 复制当前视野。

- 在设置里搜「截图快捷键」或当前键位，按回车直达对应控件。展开截图工具栏的「更多」，右键可固定一项。
- 添加「截图识字，打开翻译」模板后，在启动器输入 `flow shotzh`。识字后可复制原文、复制译文或存便签。按 `Ctrl+Shift+Enter` 仅为本次翻译开启译完复制。等待时若另有复制，Tomoyo 会保留新内容。
- 远控期间从托盘查看本机是否接管快捷键。默认按 `Ctrl+Alt+Space` 切换，也可以从托盘只截一次本机。远端是否收到按键取决于远控软件和对端设置。

## 30 秒即可感知的四大核心工作流

无需登录、零账号绑定、零 Electron 常驻后台，开箱覆盖日常高频操作：

1. **Everything 极速全盘搜索 + 侧边分类筛选** — 拼音 / 多音字 / 模糊应用启动，直连 Windows **Everything 1.4/1.5a** `WM_COPYDATA` IPC 与 Linux `fd` + `plocate` 全盘检索；结果增多时自动展开左侧分类栏并提供右侧有界实时预览。
2. **截图 / 标注 / 贴图 / 滚动长截图 / 录屏 / 拼图** — 多屏高 DPI 区域截屏、平滑矢量标注、`F3` 桌面悬浮贴图（支持全局老板键切换）、纵/横向重叠智能长截图、MP4/GIF 区域录屏与图片拼接，全部由按需子进程承担，关闭即归还 **0 MB** 内存。
3. **离线 PP-OCRv4 识字 + 多引擎并行翻译** — WinRT / Tesseract 5 与可选离线 **PP-OCRv4 Mobile ONNX** 识别，支持彩色框选审校与表格 TSV 一键复制；直连多引擎并行翻译（Google、MyMemory + 有道词典、DeepL、OpenAI 兼容接口、本地 Ollama），密钥由 DPAPI / `libsecret` 加密隔离。
4. **本地剪贴板 / 备忘录 / AI 知识库** — SQLite 剪贴板历史（含顺序粘贴栈 Paste Stack 与隐私屏蔽）、开放 `.md` + YAML Frontmatter 备忘录（`[[双向链接]]`、`@todo`、`#标签`）及本地优先 AI 助手（Ollama / OpenAI 兼容端点 + 可选 STDIO MCP）。

---

## 界面实拍与预览

<p align="center">
  <img src="assets/screenshots/hero-search-preview.png" alt="Tomoyo Launcher 极速搜索、左侧分类栏与右侧实时预览" width="840" /><br/>
  <sub><strong>Everything / fd+plocate 全盘搜索 + 分类标签栏 + 实时预览</strong> · 纯 Rust 2x2 SDF + Win32 ClearType GDI / Cairo+Pango 原生绘制（零 Electron / 零 Direct2D/WARP）</sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-ocr-overlay.png" alt="离线 PP-OCRv4 识图取字与表格 TSV 一键复制" width="100%" /><br/>
      <strong>离线 PP-OCRv4 识字 + 彩色框选 + 表格 TSV</strong><br/>
      <sub>交互式原图定位、点击校对与 Excel 一键分列复制</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-scroll-capture.png" alt="原生截图与滚动长截图自适应预览" width="100%" /><br/>
      <strong>滚动长截图 · 无黑框自适应预览</strong><br/>
      <sub>纵/横向全重叠智能拼接、5 步 <code>Ctrl+Z</code> 撤销与防抢鼠暂停</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-toolbox-workbench.png" alt="按需唤醒多引擎并行翻译工作台" width="100%" /><br/>
      <strong>多引擎并行翻译工作台 · 关窗即焚 0 MB</strong><br/>
      <sub>Svelte 5 按需 WebView 工作台（Google、MyMemory/有道、DeepL、OpenAI、Ollama）</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-settings-hotkeys.png" alt="设置中心与全局热键冲突治理" width="100%" /><br/>
      <strong>设置中心与全局热键治理</strong><br/>
      <sub>冲突进程定位、高优接管、全屏游戏与远程桌面自动避让</sub>
    </td>
  </tr>
</table>

<sub>*注：以上界面配图用于展示 Tomoyo Launcher 工作流交互；实测二进制体积与资源预算见下方表格。*</sub>

---

## 实测架构与资源预算

- **纯 Rust 2x2 SDF 原生绘制**：主壳层采用纯 Rust 2x2 SDF 抗锯齿光栅化，结合 Windows **Win32 ClearType GDI** 与 Linux **Cairo + Pango** 文本渲染（零 Electron、`tokio`、`reqwest`、`tauri`、`wry`、`d3d10warp`）。
- **极低常驻微内核**：隐藏后自动释放缓冲、收缩 SQLite 页缓存并执行 `mimalloc` 回收——**Windows Working Set 约 1.5 MB / 休眠态 Private Commit 约 22 MB**（`v2.2.6` 历史实测基线：WS 1.50–1.52 MB、Private 22.03 MB；`--strict-budget` 硬上限：WS &le; 2.0 MB、Private &le; 28.0 MB Win / &le; 45.0 MB Linux）。
- **短生命周期子进程闲置 0 MB**：重量面板（`tomoyo-webview-host`，WebView2 / WebKitGTK 4.1）与截图/插件工具（`tomoyo-capture` 及全部 `tomoyo-plugin-*`）按需拉起，闲置或关闭后完全退出并归还 **0 MB** 常驻内存。
- **8 道自动化卫生门禁（`scripts/check_hygiene.mjs --check-binaries`）**：守护全仓源码文件 &le; 450 行（软水位棘轮 &le; 35 篇 &gt; 380 行）、零禁用 Rust/npm 依赖、零 Direct2D/WARP 与字面量缩放上限、前端包体积预算、前后端 IPC 1:1 契约（52 条命令 / 56 个 `HostMessage` 变体、30/30 `HostEvent`）、LF 换行与双端 worker 对称性、6/6 `happy-dom` Svelte 5 启动验证以及 13 个 Release 二进制体积上限。
- **Protocol v3 与 4 个公开 Crate**：向下兼容的 JSON-RPC 2.0 + 混合 WebView RPC（`PROTOCOL_VERSION = 3`，`WASM_ABI_VERSION = 2`），包含 `tomoyo-protocol`、`tomoyo-everything`、`tomoyo-sdk` 与 `tomoyo-wasm-sdk`。

| Release 二进制（`v4.0.1`） | Windows x64 实测 | CI 硬上限（Win / Linux） |
|---|---|---|
| `tomoyo`（微内核主程序） | 5.30 MB | &le; 5.80 MB / &le; 6.20 MB |
| `tomoyo-webview-host`（6 个 Svelte 5 工作台） | 3.61 MB（闲置 0 MB） | &le; 4.20 MB |
| `tomoyo-capture`（截图 / 贴图 / 长截图 / 录屏） | 1.47 MB（闲置 0 MB） | &le; 1.60 MB |
| `tomoyo-plugin-clipboard`（内嵌 SQLite） | 2.08 MB（闲置 0 MB） | &le; 2.50 MB |
| 其余 9 个官方 STDIO 插件（单个） | 0.38–0.72 MB（闲置 0 MB） | &le; 0.80 MB |

完整基准数据（含标注清晰的 Linux `v2.3.0` 历史实测基线）见 [Benchmarks &amp; 8 道门禁说明](site/docs/benchmarks.md)。

---

## 12 款官方插件（+ 4 个参考示例）

分片开放注册表（`registry/index.json`）共收录 **16 款插件**（12 款官方 + 4 个跨运行时示例），均可按需独立启停：

| 插件 | ID | 运行时 | 核心能力 |
|---|---|---|---|
| **离线识图取字** | `dev.tomoyo.ocr` | STDIO | WinRT / Tesseract 5 + 可选 PP-OCRv4 ONNX，彩色高亮与表格 TSV 复制 |
| **本地 AI 助手** | `dev.tomoyo.ai` | STDIO | 本地 Ollama / OpenAI 兼容问答、总结、报错诊断、正则/命令生成与 MCP |
| **截图、贴图与录屏** | `dev.tomoyo.capture` | STDIO | 选区截图、矢量标注、长截图、`F3` 贴图、MP4/GIF 录屏与拼图 |
| **剪贴板管理中心** | `dev.tomoyo.clipboard` | STDIO | SQLite 剪贴板历史、顺序粘贴栈、图片/文件采集、标签与隐私屏蔽 |
| **开发者工具箱 DevTools** | `dev.tomoyo.devtools` | WASM | 零权限时间戳、Base64/URL、JWT、UUID 与 Cron 释义（16 MB 沙箱） |
| **Quiet.md 编辑器** | `dev.tomoyo.markdown-editor` | STDIO | 独立所见即所得 Markdown 编辑器（集成开源 `s1dashu/quiet-md`） |
| **本地快速备忘录** | `dev.tomoyo.notes` | STDIO | 开放 `.md` + YAML Frontmatter、`@todo`/`#标签` 与 `[[双向链接]]` |
| **本地 Git 仓库速跳** | `dev.tomoyo.projects` | STDIO | 零子进程解析 `.git/HEAD`，一键直开编辑器/终端 |
| **正则表达式实验室** | `dev.tomoyo.regex` | WASM | 零权限实时捕获组高亮与防 ReDoS 有界回溯 |
| **SSH 主机速连** | `dev.tomoyo.ssh` | STDIO | 只读解析 `~/.ssh/config`（支持 `Include`，绝不读取私钥） |
| **多源对照翻译** | `dev.tomoyo.translate` | STDIO | Google、MyMemory + 有道词典、DeepL、OpenAI 兼容与 Ollama |
| **窗口布局 WinLayout** | `dev.tomoyo.winlayout` | STDIO | 跨平台分屏/四象限/居中预设（Win32 / KWin 6 Wayland / Hyprland / Sway） |

参考示例覆盖全部 4 种运行时：Rust（`example-hello`）、Python（`example-python`）、WASM（`example-wasm`）与 WebView + 基础 `window.utools` 兼容层（`example-webview-json`）。

---

## 常用按键与指令

| 快捷键 / 输入 | 说明 |
|---|---|
| `Alt+Space` / `Esc` | 呼出主窗口 · 两段式静音清屏与隐藏 |
| `Ctrl+Tab` / `Ctrl+1..9` | 切换左侧分类筛选 · `@tag` 行内过滤 |
| `f <关键词>` | Everything（Windows）/ `fd` + `plocate`（Linux）全盘检索 |
| `F1` / `Alt+S` / `F3` | 区域与滚动截图 · 一键桌面贴图（再按开关隐藏） |
| `Alt+T` / `fy <文本>` | 划词与多引擎并行对照翻译 |
| `Alt+V` / `cb` | 剪贴板历史、顺序粘贴栈与工作台 |
| `note` / `bw` | 打开本地 Markdown 快速备忘录 |
| `ai` / `ask` / `kb` | 本地 AI 助手与知识库 |
| `Ctrl+,` / `:stats` | 打开设置中心 · 查看内存、句柄与活跃插件状态 |

---

## 安装与源码构建

前往 [GitHub Releases](https://github.com/q871958549/Tomoyo/releases) 下载对应平台产物（每个版本均附带 `SHA256SUMS.txt` 与 SLSA 构建溯源证明）：

| 平台与架构 | 推荐下载文件 | 说明 |
|---|---|---|
| **Windows 10 / 11 (x64)** | `Tomoyo-v*-windows-x64-setup.exe` | 免 UAC 标准安装向导（完整套件或 Minimal Core） |
| **Windows 10 / 11 (x64 便携版)** | `Tomoyo-v*-windows-x64-portable.zip` | 解压即用（无管理员权限 / U 盘适用） |
| **Windows 11 (ARM64)** | `Tomoyo-v*-windows-arm64-portable.zip` | Snapdragon X / ARM64 原生便携包 |
| **Linux (x86_64)** | `Tomoyo-v*-linux-x86_64.tar.gz` | 解压后运行 `./scripts/install-local.sh` 部署 |
| **Linux (ARM64)** | `Tomoyo-v*-linux-arm64.tar.gz` | Linux ARM64 原生桌面归档 |

包管理器支持：Winget（`TomoyoContributors.Tomoyo`）、Scoop（`packaging/scoop/tomoyo.json`）及 Arch/AUR（`packaging/linux/aur-tomoyo-launcher/`）。

```bash
cd frontend && npm ci && npm run build && cd ..
cargo build --release --workspace
node scripts/check_hygiene.mjs --check-binaries
```

---

## 文档导航

- [架构说明](docs/ARCHITECTURE.md) · [插件协议 v3](docs/PLUGIN_PROTOCOL.md) · [插件开发指南](docs/PLUGIN_DEV_GUIDE.md) · [uTools 兼容矩阵](docs/UTOOLS_COMPAT.md)
- [启动器对比](site/docs/comparison.md) · [基准测试与 8 道门禁](site/docs/benchmarks.md) · [编码规范](docs/CODING_STANDARDS.md)
- [分发与 SLSA 溯源](docs/DISTRIBUTION.md) · [发版签名与 Profile](docs/RELEASE_SIGNING.md) · [llms.txt](llms.txt)

双协议开源：**MIT OR Apache-2.0**（[LICENSE-MIT](LICENSE-MIT) | [LICENSE-APACHE](LICENSE-APACHE)）。
