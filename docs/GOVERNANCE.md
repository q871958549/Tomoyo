# Tomoyo 十年长期维护与内核冻结宪章 (Governance & Kernel-Freeze Charter)

> **适用范围**：本宪章自 Stage 8 完结日起长期生效，旨在确保 Tomoyo 作为个人计算外壳在未来 5–10 年保持零膨胀、高可靠与低维护成本。

---

## 1. 微内核冻结原则 (Microkernel Freeze)

1. **`tomoyo-app` 与 `tomoyo-core` 正式进入功能封板期**：
   - 仅允许合入 **缺陷修复、操作系统升级适配**（Windows 11 / KDE Plasma / Hyprland / Sway / GNOME Wayland / macOS SDK）、**安全性修补** 与 **性能/内存优化**。
   - 任何新效率想法一律禁止直接合入核心二进制。
2. **新能力准入「两铁律 + 30 天检验」**：
   - ① *能否完全运行在按需拉起、闲置归零的独立 STDIO / WASM 插件进程内？*（`tomoyo-sdk` / `tomoyo-wasm-sdk`）
   - ② *开发者自身在日常工作流中连续使用满 30 天仍保持高频刚需？* 未通过即果断归档删除，不留僵尸功能。

---

## 2. 定量工程护栏 (Non-Negotiable Quantitative Ceilings)

所有合入 `main` 分支的提交必须通过 [`scripts/check_hygiene.mjs`](../scripts/check_hygiene.mjs) 与 `--self-test --strict-budget`：

| 门禁维度 | 强制红线 | 当前守门工具 |
|---|---|---|
| 单文件行数上限 | 硬顶 **`≤ 450` 行** · 软水位棘轮 **`≤ 35`**（`> 380` 行） | `check_hygiene.mjs [1/8]` |
| 单函数 / 方法体行数 | **`≤ 80` 行** | `clippy.toml` |
| 禁入重型依赖 | 零 `tokio`/`reqwest`/`rustls`/`electron`/`react` | `check_hygiene.mjs [2/8]` |
| 前端单文件包体积 | `settings.html ≤ 300 KB` · 插件工作台 `≤ 150 KB` | `check_hygiene.mjs [4/8]` |
| 跨端对称性 | Win/Linux 异步工人 1:1、重载模式 1:1、LF 行尾、`should_auto_inline_translate` 双端调用 | `check_hygiene.mjs [6/8]` |
| Release 二进制体积 | `tomoyo ≤ 6.2 MB (Linux) / 5.8 MB (Win)` · `capture ≤ 1.6 MB` | `check_hygiene.mjs [8/8]` |
| 休眠内存与句柄泄漏 | Windows Private **`≤ 28 MB`** · 100 轮压测 `Handles +0` | `--self-test --strict-budget` |
| 日常工作流全绿 | 核心插件、AI RPC、`kb` 与 `flows` 一键端到端通过 | `node scripts/daily-smoke-check.mjs` |

---

## 3. 十年纯文本资产耐久承诺

- 所有个人长期资产（`config.toml`、`config.local.toml`、`snippets.toml`、`flows.toml`、`mcp.toml`、`notes/*.md`）坚持人类可读纯文本 + 前向容错设计（未知字段平滑忽略、缺失字段安全回落默认值），并由 [`schema_migration_durability.rs`](../crates/tomoyo-core/tests/schema_migration_durability.rs) 与 `tomoyo-cli doctor` 持续验证。
- 加密凭据通过 [`tomoyo-cli secrets`](../crates/tomoyo-cli/src/secrets_vault.rs)（PBKDF2-HMAC-SHA256 200,000 轮 + Encrypt-then-MAC）实现零厂商锁定跨机迁移。

---

## 4. 发版与生态节奏

- 日常代码修复在全量验收（含 5 路 GitHub Actions CI 全绿）通过后同步至 `origin/main`。
- 推送 `v*` 版本标签、触发 GitHub Release、公开 `crates.io` 发布及 AUR / Winget / Scoop 提交均**严格遵循个人实际使用稳定性与明确确认后手动开启**。
