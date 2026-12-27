# Tomoyo Launcher 分发与软件供应链信任指南 (Distribution & Supply-Chain Trust)

本文档汇总 Tomoyo Launcher（当前版本 **`v4.1.0`**，**Protocol v3**）的官方分发通道、4 个公开 Rust Crate 流水线、SLSA 构建溯源校验以及开源代码签名接入规范。

---

## 1. SLSA 构建溯源与 SHA-256 校验（已内置）

[v4.1.0 下载页](https://github.com/q871958549/Tomoyo/releases/tag/v4.1.0) 提供五个安装包和统一的 `SHA256SUMS.txt`。

| 系统 | 下载内容 |
|---|---|
| Windows x64 | 安装向导或便携 ZIP |
| Windows ARM64 | 便携 ZIP |
| Linux x86_64 / ARM64 | 对应架构的 tar.gz，解压后运行 `./scripts/install-local.sh` |

[构建任务](https://github.com/q871958549/Tomoyo/actions/workflows/release.yml) 单独保存 `packaging-manifests-windows` 和 `packaging-manifests-linux`。macOS 应用包与 SDK 的构建和发布独立处理。

- **macOS (`Tomoyo.app`)**：通过 [`packaging/macos/build-app-bundle.sh`](../packaging/macos/build-app-bundle.sh) 生成包含 `LSUIElement=true`、`NSHighResolutionCapable=true` 的原生应用包并支持可选 `CODESIGN_IDENTITY` 公证签名（`--check` 已接入 macOS CI）
- **4 个公开 Rust SDK crates（[`publish-sdk.yml`](../.github/workflows/publish-sdk.yml)）**：支持一键 `dry_run` 校验与按拓扑顺序发布 `tomoyo-protocol`、`tomoyo-everything`、`tomoyo-sdk`、`tomoyo-wasm-sdk` 至 `crates.io`
- **GitHub Artifact Attestations（SLSA Build Provenance）**：每一份安装包、便携包与 Linux/ARM64 归档均附带加密构建证明。

用户可在安装前通过 GitHub CLI 一键核验二进制是否 100% 由公开源码在 GitHub Actions 官方流水线构建：

```powershell
gh attestation verify Tomoyo-v4.1.0-windows-x64-setup.exe -R q871958549/Tomoyo
```

---

## 2. 提交至 Windows Package Manager (`winget-pkgs`)

每个 Release 已自动产出 `ManifestVersion: 1.28.0` 并填充最新 `PackageVersion`、`ReleaseDate`、`DisplayName` 与 `InstallerSha256` 的 4 件套清单（`TomoyoContributors.Tomoyo*.yaml`）；Windows MSVC 目标已通过 `.cargo/config.toml` 启用 `+crt-static` 静态运行库，无需预装 VC++ Redistributable。配合 `packaging/winget/` 清单模板，可使用 `wingetcreate` 更新：

```powershell
wingetcreate update TomoyoContributors.Tomoyo `
  --version 4.1.0 `
  --urls "https://github.com/q871958549/Tomoyo/releases/download/v4.1.0/Tomoyo-v4.1.0-windows-x64-setup.exe" `
  --submit
```

---

## 3. 提交至 Scoop（官方 `extras` Bucket）

每个 Release 已自动产出同时包含 `64bit` 与 `arm64` 架构及独立 SHA-256 的 `tomoyo.scoop.json`（含 `checkver` 与 `autoupdate` 配置）：

```powershell
# 解压 packaging-manifests-windows 后，在清单所在目录运行
scoop install .\tomoyo.scoop.json
```

满足 Scoop `extras` 收录标准后，可将 `packaging/scoop/tomoyo.json` 提交 PR 至 `ScoopInstaller/Extras`。

---

## 4. 开源公益代码签名接入路径（消除 Windows SmartScreen 警告）

Tomoyo Launcher 采用 `MIT OR Apache-2.0` 双开源协议，符合 [SignPath Foundation](https://signpath.org/) 免费开源项目 Authenticode 代码签名资格。通过 `.github/workflows/release.yml` 中的可选签名钩子（或接入 `signpath/github-action-submit-signing-request`）对主程序、宿主与安装包签名并重算 `SHA256SUMS.txt` 后，即可实现零 SmartScreen 警告安装。
