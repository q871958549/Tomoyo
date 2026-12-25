# Tomoyo WASM Plugin Starter Template

Build a **zero-permission, cross-platform (Windows / Linux / macOS single build), 16 MB memory-capped** Tomoyo Launcher WebAssembly plugin in **3 minutes** (Protocol v3 · WASM ABI v2 · `v4.0.1`).

## 3-Minute Quickstart

1. **Add the WASM target** (first time only):
   ```bash
   rustup target add wasm32-unknown-unknown
   ```
2. **Copy this template into a standalone repo** and switch `tomoyo-wasm-sdk` in `Cargo.toml` to the Git tag:
   ```toml
   tomoyo-wasm-sdk = { git = "https://github.com/q871958549/Tomoyo", tag = "v4.0.1" }
   ```
3. **Customize identity & logic**: edit `tomoyo-plugin.toml` (Protocol v3 manifest) and `src/lib.rs`.
4. **Test & compile**:
   ```bash
   cargo test
   cargo build --target wasm32-unknown-unknown --release
   cp target/wasm32-unknown-unknown/release/*.wasm plugin.wasm
   ```
5. **Run with `tomoyo-cli`**:
   ```bash
   tomoyo-cli dev . --query "hello" --once
   ```
6. **Release & submit to the open registry**:
   Push `git tag v0.1.0 && git push origin v0.1.0` — `.github/workflows/release-plugin.yml` builds the cross-platform ZIP and `SHA256SUMS.txt`. Open a PR against `registry/` in Tomoyo Launcher to make it installable with zero login wall.

## Built-in WASM ABI v2 Host Imports (`tomoyo_wasm_sdk::host`)

| API | Description |
| --- | --- |
| `host::now_unix()` / `host::now_ms()` | Host UTC clock (seconds / milliseconds) |
| `host::kv_get(key)` / `host::kv_set(key, val)` | Plugin-scoped persistent key-value storage (16 KB/value) |
| `host::log(msg)` | Structured debug trace forwarded to Tomoyo log |
| `PreviewSpec::RichCard` | Native declarative card UI rendered with 0 MB WebView cost |
