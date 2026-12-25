# Tomoyo Launcher 分发与软件供应链信任指南 (Distribution & Supply-Chain Trust)

本文档汇总 Tomoyo Launcher（当前版本 **`v4.0.1`**，**Protocol v3**）的官方分发通道、4 个公开 Rust Crate 流水线、SLSA 构建溯源校验以及开源代码签名接入规范。

---

## 1. SLSA 构建溯源与 SHA-256 校验（已内置）

自 `v2.2.0` 起（并在 `v4.0.0` / `v4.0.1` 扩展至 Linux ARM64 与独立 SDK 发布流水线），每次 GitHub Release 由 GitHub Actions 自动产出：
- **Windows x64**：`Tomoyo-vX.Y.Z-windows-x64-setup.exe`（免 UAC 安装包，支持 Full Suite 与 Minimal Core）、`Tomoyo-vX.Y.Z-windows-x64-portable.zip`、`SHA256SUMS.txt`
- **Windows ARM64**：`Tomoyo-vX.Y.Z-windows-arm64-portable.zip`、`SHA256SUMS-arm64.txt`
- **Linux x86_64 / ARM64**：`Tomoyo-vX.Y.Z-linux-x86_64.tar.gz`、`Tomoyo-vX.Y.Z-linux-arm64.tar.gz`（经 `scripts/package-linux-tarball.sh --verify` 验证解压安装）、Arch/AUR `PKGBUILD`/`.SRCINFO` 与 `SHA256SUMS-linux*.txt`
- **macOS (`Tomoyo.app`)**：通过 [`packaging/macos/build-app-bundle.sh`](../packaging/macos/build-app-bundle.sh) 生成包含 `LSUIElement=true`、`NSHighResolutionCapable=true` 的原生应用包并支持可选 `CODESIGN_IDENTITY` 公证签名（`--check` 已接入 macOS CI）
- **4 个公开 Rust SDK crates（[`publish-sdk.yml`](../.github/workflows/publish-sdk.yml)）**：支持一键 `dry_run` 校验与按拓扑顺序发布 `tomoyo-protocol`、`tomoyo-everything`、`tomoyo-sdk`、`tomoyo-wasm-sdk` 至 `crates.io`
- **GitHub Artifact Attestations（SLSA Build Provenance）**：每一份安装包、便携包与 Linux/ARM64 归档均附带加密构建证明。

用户可在安装前通过 GitHub CLI 一键核验二进制是否 100% 由公开源码在 GitHub Actions 官方流水线构建：

```powershell
gh attestation verify Tomoyo-v4.0.1-windows-x64-setup.exe -R q871958549/Tomoyo
```

---

## 2. 提交至 Windows Package Manager (`winget-pkgs`)

每个 Release 已自动产出 `ManifestVersion: 1.28.0` 并填充最新 `PackageVersion`、`ReleaseDate`、`DisplayName` 与 `InstallerSha256` 的 4 件套清单（`TomoyoContributors.Tomoyo*.yaml`）；Windows MSVC 目标已通过 `.cargo/config.toml` 启用 `+crt-static` 静态运行库，无需预装 VC++ Redistributable。配合 `packaging/winget/` 清单模板，可使用 `wingetcreate` 更新：

```powershell
wingetcreate update TomoyoContributors.Tomoyo `
  --version 4.0.1 `
  --urls "https://github.com/q871958549/Tomoyo/releases/download/v4.0.1/Tomoyo-v4.0.1-windows-x64-setup.exe" `
  --submit
```

---

## 3. 提交至 Scoop（官方 `extras` Bucket）

每个 Release 已自动产出同时包含 `64bit` 与 `arm64` 架构及独立 SHA-256 的 `tomoyo.scoop.json`（含 `checkver` 与 `autoupdate` 配置）：

```powershell
scoop install https://github.com/q871958549/Tomoyo/releases/download/v4.0.1/tomoyo.scoop.json
```

满足 Scoop `extras` 收录标准后，可将 `packaging/scoop/tomoyo.json` 提交 PR 至 `ScoopInstaller/Extras`。

---

## 4. 开源公益代码签名接入路径（消除 Windows SmartScreen 警告）

Tomoyo Launcher 采用 `MIT OR Apache-2.0` 双开源协议，符合 [SignPath Foundation](https://signpath.org/) 免费开源项目 Authenticode 代码签名资格。通过 `.github/workflows/release.yml` 中的可选签名钩子（或接入 `signpath/github-action-submit-signing-request`）对主程序、宿主与安装包签名并重算 `SHA256SUMS.txt` 后，即可实现零 SmartScreen 警告安装。
