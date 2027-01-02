# Tomoyo Launcher 分发与软件供应链信任指南 (Distribution & Supply-Chain Trust)

本文档汇总 Tomoyo Launcher（当前版本 **`v4.3.0`**，**Protocol v3**）的一键开源分发通道（AUR `-bin`、Debian/Ubuntu `.deb`、Nix Flake、Winget、Scoop）、统一清单自动同步器、SLSA 构建溯源以及 SignPath Foundation 代码签名接入规范。

---

## 1. 一键安装通道速查 (One-Command Installation)

### Arch Linux / CachyOS (AUR `-bin` 免编译与源码版)

[`packaging/linux/aur-tomoyo-launcher-bin/`](../packaging/linux/aur-tomoyo-launcher-bin/PKGBUILD) 直接拉取官方预编译二进制套件（同时支持 `x86_64` 与 `aarch64`），数秒内完成部署；源码编译版见 [`packaging/linux/aur-tomoyo-launcher/`](../packaging/linux/aur-tomoyo-launcher/PKGBUILD)：

```bash
# 免编译二进制版（推荐，x86_64 / aarch64）
yay -S tomoyo-launcher-bin

# 或本地直接通过 AUR -bin 清单构建安装
cd packaging/linux/aur-tomoyo-launcher-bin && makepkg -si
```

### Debian / Ubuntu (`.deb`，`amd64` 与 `arm64`)

每个 Release 自动通过零 root 脚本 [`scripts/package-linux-deb.sh`](../scripts/package-linux-deb.sh) 构建并校验符合 `/usr` FHS 规范的 `.deb` 安装包（含全部 15 个二进制、16 款内置/官方插件、Hicolor 图标与 `.desktop` 快捷项，兼容 Ubuntu 22.04/24.04 `t64` 与 Debian 12/13）：

```bash
# amd64 (ARM64 设备将 amd64 替换为 arm64)
curl -fLO https://github.com/q871958549/Tomoyo/releases/download/v4.3.0/Tomoyo-v4.3.0-linux-amd64.deb
sudo apt install ./Tomoyo-v4.3.0-linux-amd64.deb

# 本地零 root 打包与元数据/权限完整性校验
bash scripts/package-linux-deb.sh v4.3.0 amd64 dist/Tomoyo-v4.3.0-linux-amd64.deb --verify
```

### NixOS / Nix Flake (`x86_64-linux` 与 `aarch64-linux`)

仓库根目录 [`flake.nix`](../flake.nix) 提供基于 `autoPatchelfHook` 与 `wrapGAppsHook3` 的可复现二进制包（`tomoyo-bin`）以及包含完整 GTK3/WebKitGTK 4.1/Wayland 依赖的开发者 `devShells`：

```bash
# 免安装直接运行
nix run github:q871958549/Tomoyo

# 安装至当前用户 Nix Profile
nix profile install github:q871958549/Tomoyo

# 进入贡献者构建环境
nix develop github:q871958549/Tomoyo
```

### Windows (`winget` 与 `scoop`)

Windows MSVC 目标已通过 `.cargo/config.toml` 启用 `+crt-static` 静态运行库，零 VC++ Redistributable 依赖：

```powershell
# Windows Package Manager (winget 1.28.0 清单见 packaging/winget/)
winget install TomoyoContributors.Tomoyo

# Scoop (同时支持 x64 与 Windows on ARM64，清单见 packaging/scoop/tomoyo.json)
scoop install https://raw.githubusercontent.com/q871958549/Tomoyo/main/packaging/scoop/tomoyo.json
```

---

## 2. 跨平台包管理器清单统一同步 (`scripts/sync-package-manifests.mjs`)

[`scripts/sync-package-manifests.mjs`](../scripts/sync-package-manifests.mjs) 基于纯 Node.js ESM（零额外 npm 依赖），从发版合并后的 `SHA256SUMS.txt` 一次性确定性更新并校验四大生态清单：

1. `packaging/linux/aur-tomoyo-launcher-bin/PKGBUILD` 与 `.SRCINFO`（`x86_64` + `aarch64`）
2. `packaging/scoop/tomoyo.json`（`64bit` + `arm64` 独立 SHA-256，LF）
3. `packaging/winget/TomoyoContributors.Tomoyo*.yaml`（`ManifestVersion: 1.28.0` 四件套，大写 `InstallerSha256`，CRLF）
4. `flake.nix`（`version` 与 `x86_64-linux` / `aarch64-linux` SHA-256）
5. `packaging/homebrew/Casks/tomoyo.rb`（`macOS 13+` Apple Silicon `arm64` `.dmg` SHA-256）

```bash
# CI / 本地干跑防漂移校验（不改写工作区）
node scripts/sync-package-manifests.mjs --check

# 发版后根据 SHA256SUMS.txt 同步全部清单
node scripts/sync-package-manifests.mjs --version 4.3.0 --sha256sums SHA256SUMS.txt
```

### 云端全自动发版（GitHub Actions `workflow_run`）

推送修改了 `Cargo.toml` `[workspace.package].version` 的提交至 `main` 且 **`CI` 全绿**后，[`.github/workflows/release.yml`](../.github/workflows/release.yml) 的 `prepare-gate` 会自动检测到远端尚无 `v<version>` 标签，随后在云端零人工干预完成：四架构构建 → 创建附注标签 `v<version>` → 提取 `docs/RELEASE_NOTES_NEXT.md` 对应章节 → SLSA 溯源证明与 Release 发布 → 自动回写同步后的 `packaging/` 与 `flake.nix` SHA-256 清单至 `main`（`[skip ci]`）。未升版本号的日常提交将在 `~10s` 内自动跳过。

提交至官方上游仓库：
- **Winget (`microsoft/winget-pkgs`)**：`wingetcreate update TomoyoContributors.Tomoyo --version 4.3.0 --urls "https://github.com/q871958549/Tomoyo/releases/download/v4.3.0/Tomoyo-v4.3.0-windows-x64-setup.exe" --submit`
- **Scoop (`ScoopInstaller/Extras`)**：将同步后的 `packaging/scoop/tomoyo.json` 提交 PR。

---

## 3. SLSA 构建溯源、macOS 应用包与公开 Rust SDK

[v4.3.0 下载页](https://github.com/q871958549/Tomoyo/releases/tag/v4.3.0) 提供精简的顶层平台安装包与统一 `SHA256SUMS.txt`；自动同步的包管理器清单单独保留于 [Release 工作流](https://github.com/q871958549/Tomoyo/actions/workflows/release.yml) 的 `packaging-manifests-unified` Artifact 中，保持下载页清爽。

- **GitHub Artifact Attestations（SLSA Level 3）**：所有发布产物与 `SHA256SUMS.txt` 均附带加密构建证明：
  ```bash
  gh attestation verify Tomoyo-v4.3.0-windows-x64-setup.exe -R q871958549/Tomoyo
  gh attestation verify Tomoyo-v4.3.0-linux-amd64.deb -R q871958549/Tomoyo
  ```
- **macOS (`Tomoyo.app`)**：通过 [`packaging/macos/build-app-bundle.sh`](../packaging/macos/build-app-bundle.sh) 生成原生应用包（`LSUIElement=true`、`NSHighResolutionCapable=true`），支持可选 `CODESIGN_IDENTITY` 签名与 `--check` CI 门禁。
- **4 个公开 Rust SDK crates（[`publish-sdk.yml`](../.github/workflows/publish-sdk.yml)）**：支持 `dry_run` 校验与按拓扑顺序发布 `tomoyo-protocol`、`tomoyo-everything`、`tomoyo-sdk`、`tomoyo-wasm-sdk` 至 `crates.io`。

---

## 4. SignPath Foundation 开源代码签名钩子（零编辑自动激活）

Tomoyo Launcher 采用 `MIT OR Apache-2.0` 双开源协议，符合 [SignPath Foundation](https://signpath.org/) 免费开源项目 Authenticode 代码签名资格。[`.github/workflows/release.yml`](../.github/workflows/release.yml) 已在 `SHA256SUMS.txt` 计算与清单同步**之前**内置 `signpath/github-action-submit-signing-request@v2.1` 条件步骤（`if: ${{ env.SIGNPATH_API_TOKEN != '' }}`）：

| GitHub 配置项 | 类型 | 说明 |
|---|---|---|
| `SIGNPATH_API_TOKEN` | Repository Secret | 配置后自动激活 Windows x64 / ARM64 SignPath 签名；未配置时静默跳过 |
| `SIGNPATH_ORGANIZATION_ID` | Repository Variable / Secret | SignPath Foundation 分配的组织 UUID |
| `SIGNPATH_PROJECT_SLUG` | Repository Variable（可选） | 默认 `tomoyo` |
| `SIGNPATH_SIGNING_POLICY_SLUG` | Repository Variable（可选） | 默认 `release-signing` |
| `WINDOWS_CERT_PFX_BASE64` / `WINDOWS_CERT_PASSWORD` | Repository Secret（可选） | 本地自管 `.pfx` + DigiCert RFC 3161 时间戳备用通道 |

配置 `SIGNPATH_API_TOKEN` 与 `SIGNPATH_ORGANIZATION_ID` 后无需修改任何工作流代码，下次发布即自动完成主程序、插件二进制及 Inno Setup 安装向导的 Authenticode 签名，并将签名后的最终哈希写入 `SHA256SUMS.txt`、Winget 与 Scoop 清单。
