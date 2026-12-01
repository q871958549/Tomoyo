<p align="center">
  <img src="assets/tomoyo-wordmark.png" alt="Tomoyo Launcher" width="680" />
</p>

<p align="center">
  <strong>开源、轻量、原生的桌面效率启动器与工具箱（Linux &amp; Windows）</strong>
</p>

<p align="center">
  <a href="https://github.com/q871958549/Tomoyo/actions/workflows/ci.yml"><img src="https://github.com/q871958549/Tomoyo/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue.svg" alt="License" /></a>
  <img src="https://img.shields.io/badge/platform-Linux%20(KDE%20Wayland%2FX11)%20%7C%20Windows%2010%2F11-1793D1.svg" alt="Linux & Windows" />
</p>

---

## 界面实拍

<p align="center">
  <img src="assets/screenshots/hero-search-preview.png" alt="Tomoyo 极速搜索、左侧分类栏与右侧实时预览" width="840" /><br/>
  <sub><strong>Everything 全盘直连 + 分类标签栏 + 实时上下文预览</strong> · 纯原生 Rust D2D 绘制，闲置常驻仅约 1.2 MB</sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-ocr-overlay.png" alt="离线 PP-OCRv4 识图取字与表格 TSV 一键复制" width="100%" /><br/>
      <strong>离线 PP-OCRv4 识字 + 彩色框选 + 表格 TSV</strong><br/>
      <sub>交互式 SVG 原图定位、点击校对与 Excel 一键分列复制</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-scroll-capture.png" alt="原生截图与滚动长截图 2.1 无黑框自适应预览" width="100%" /><br/>
      <strong>滚动长截图 2.1 · 无黑框自适应预览</strong><br/>
      <sub>纵/横向全重叠智能拼接、5 步 <code>Ctrl+Z</code> 撤销与防抢鼠暂停</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-toolbox-workbench.png" alt="按需唤醒多引擎并行翻译与高效工具箱" width="100%" /><br/>
      <strong>按需效率工作台 · 用完即焚 0 MB 闲置</strong><br/>
      <sub>多源并行翻译、SQLite 剪贴板粘贴栈、本地 AI 与 16 款官方插件</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-settings-hotkeys.png" alt="现代设置中心与全局热键冲突治理" width="100%" /><br/>
      <strong>设置中心与全局热键治理</strong><br/>
      <sub>热键占坑抓现行、高优接管、全屏游戏与远程桌面自动避让</sub>
    </td>
  </tr>
</table>

---

## 核心特性

- **极速本地搜索与实时预览**：拼音 / 首字母 / 模糊匹配本地应用，直连 Windows Everything 1.4/1.5a 与 Linux `fd` + `plocate` 全盘检索；结果过多时自动展开左侧分类标签栏并支持右侧实时预览。
- **按需唤醒的一体化工具箱**：内置区域截图 / 滚动长截图 / 屏幕贴图与录屏、离线 OCR 识字、SQLite 剪贴板历史、多引擎对照翻译与本地 Markdown 备忘录。
- **极低常驻内存，闲置自动休眠**：核心启动器基于纯 Rust 原生绘制（零 Electron / 零浏览器常驻后台），窗口隐藏后自动释放缓冲并整理内存；重量面板与插件用完即焚。
- **超级面板与全局热键治理**：右键长按即可无痕划词翻译 / 处理选中文本与文件；内置热键占用扫描，一键定位冲突进程，自动避让全屏游戏与远程桌面。
- **开放的多运行时插件生态**：支持搜索框直接检索插件并快捷直达设置（如 `备忘录 设置`）；支持 Rust STDIO、Python、`wasmi` WASM 沙箱与 WebView（兼容基础 `uTools` API）。

---

## 常用按键与指令

| 快捷键 / 输入 | 说明 |
|---|---|
| `Alt+Space` / `Esc` | 呼出主窗口 · 两段式静音清屏与隐藏 |
| `Ctrl+Tab` / `Ctrl+1..9` | 切换文件分类筛选 · `@tag` 行内过滤 |
| `备忘录 设置` / `Ctrl+Enter` | 搜索已安装插件并直达对应插件设置 |
| `f <关键词>` | Everything / `fd` 全盘文件搜索 |
| `F1` / `Alt+S` / `F3` | 区域与滚动截图 · 一键桌面贴图（再按开关隐藏） |
| `Alt+T` / `fy <文本>` | 划词与多引擎对照翻译 |
| `Alt+C` / `cb` | 剪贴板历史与顺序粘贴栈 |
| `note` / `bw` | 打开本地备忘录工作台 |
| `Ctrl+,` / `:stats` | 打开设置中心 · 查看内存与插件状态 |

---

## 安装与源码构建

前往 [GitHub Releases](https://github.com/q871958549/Tomoyo/releases) 选择对应平台（每个版本仅保留核心包 + 统一 `SHA256SUMS.txt`）：

| 平台与架构 | 推荐下载文件 | 说明 |
|---|---|---|
| **Windows 10 / 11 (x64)** | `Tomoyo-v*-windows-x64-setup.exe` | **推荐首选**：标准安装向导，支持完整套件或 Minimal Core 勾选 |
| **Windows 10 / 11 (x64 便携版)** | `Tomoyo-v*-windows-x64-portable.zip` | 免安装解压即用（U 盘 / 无管理员权限适用） |
| **Windows 11 (ARM64)** | `Tomoyo-v*-windows-arm64-portable.zip` | Snapdragon X / ARM64 原生便携包 |
| **Linux (x86_64)** | `Tomoyo-v*-linux-x86_64.tar.gz` | 解压后运行 `./scripts/install-local.sh` 即可部署 |
| **Linux (ARM64)** | `Tomoyo-v*-linux-arm64.tar.gz` | Linux ARM64 桌面发行版压缩包 |

- **源码构建**：

```bash
cd frontend && npm ci && npm run build && cd ..
cargo build --release --workspace
```

> 更多开发与架构细节见 [`docs/`](docs/)（[架构说明](docs/ARCHITECTURE.md)、[插件协议](docs/PLUGIN_PROTOCOL.md)、[编码规范](docs/CODING_STANDARDS.md)）。双协议开源：**MIT / Apache-2.0**（[LICENSE-MIT](LICENSE-MIT) | [LICENSE-APACHE](LICENSE-APACHE)）。
