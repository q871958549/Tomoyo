# Tomoyo Launcher Plugin Developer Guide

Build lightweight plugins for **Tomoyo Launcher** (`Windows` & `Linux`) on **Protocol v3** (`protocol_version = 3`) with **0 MB idle resident memory** — binaries and WebViews spawn on demand and are reaped automatically when idle or closed.

---

## 1. Choose a Plugin Runtime

| Runtime | `[runtime].kind` | Best For | Isolation & Persistence |
|---|---|---|---|
| **Rust STDIO** | `"stdio_jsonrpc"` | Fast local indexers, native OS helpers, CLI wrappers | Native binary using [`crates/tomoyo-sdk`](../crates/tomoyo-sdk/src/lib.rs); Windows Job Object / Linux process group + `PR_SET_PDEATHSIG` |
| **Python (or any lang)** | `"stdio_jsonrpc"` | Rapid scripts, API helpers, existing automation | Newline-delimited JSON-RPC 2.0 on `stdin`/`stdout`; logs strictly to `stderr` |
| **WASM Sandbox** | `"wasm"` | Calculators, JWT/hash/regex tools, pure transforms | `wasmi` fuel-metered sandbox (`max_fuel` + memory cap), zero ambient FS/network access |
| **WebView (Pure UI or Hybrid)** | `"webview"` or `[ui]` alongside STDIO/WASM | Rich editors, JSON/API tools, migrating pure-frontend uTools plugins | Ephemeral `tomoyo-webview-host` (WebView2 / WebKitGTK 4.1); `window.tomoyo` + optional `window.utools` + **JSON file** `db`/`dbStorage` (2,000 docs/plugin, *not* SQLite) |

---

## 2. Your First Plugin in 3 Minutes (`tomoyo-cli`)

Pick one runtime below, scaffold it, verify the manifest + smoke query, and test interactively:

### Option A — Rust (`stdio_jsonrpc`, `tomoyo-sdk`)

```bash
# 1. Scaffold (binds git dep outside repo; pass --sdk-dir /path/to/Tomoyo/crates for local dev)
tomoyo-cli new my-rust --lang rust --dir ~/tomoyo-plugins

# 2. Build, validate manifest, and run a smoke query
cd ~/tomoyo-plugins/my-rust
tomoyo-cli dev . --build --query "hello" --once
tomoyo-cli verify .
```

Minimal handler (`src/main.rs`):

```rust
use tomoyo_sdk::*;

struct MyPlugin;
impl TomoyoPlugin for MyPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("My Plugin", "0.1.0")
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let text = ctx.input_or("Tomoyo");
        vec![
            ResultItem::plugin("my:1", "dev.community.my-rust", format!("Hello {text}!"), "Copy greeting")
                .with_monogram("RS")
                .with_badge("RUST")
                .with_copy(text)
                .with_action(ActionSpec::copy(text)),
        ]
    }
}

fn main() {
    tomoyo_sdk::run(MyPlugin);
}
```

### Option B — Python (`stdio_jsonrpc`, zero dependencies)

```bash
tomoyo-cli new my-py --lang python --dir ~/tomoyo-plugins
cd ~/tomoyo-plugins/my-py
tomoyo-cli dev . --query "world" --once
tomoyo-cli verify .
```

Minimal loop speaking Protocol v3 JSON-RPC 2.0 on `stdin`/`stdout`:

```python
import json, sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    rid, method, params = req.get("id", 0), req.get("method", ""), req.get("params", {})
    if method == "tomoyo/handshake":
        res = {"protocol_version": 3, "name": "Py Demo", "version": "0.1.0"}
    elif method == "tomoyo/query":
        q = (params.get("args") or "").strip() or "world"
        res = {"items": [{"id": "py:1", "provider_id": "dev.community.my-py", "title": f"Hello {q}", "category": "plugin", "score": 9500, "actions": [{"id": "copy", "label": "Copy", "kind": {"type": "copy_text", "text": q}}]}]}
    elif method == "tomoyo/call":
        res = {"echo": params.get("params")}
    elif method == "tomoyo/shutdown":
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": rid, "result": {"ok": True}}) + "\n")
        sys.stdout.flush()
        break
    else:
        res = {"hide_window": True}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": rid, "result": res}) + "\n")
    sys.stdout.flush()
```

### Option C — Sandboxed WASM (`wasm`, `tomoyo-wasm-sdk`)

```bash
tomoyo-cli new my-wasm --lang wasm --dir ~/tomoyo-plugins
cd ~/tomoyo-plugins/my-wasm
cargo build --target wasm32-unknown-unknown --release
tomoyo-cli verify .
```

```rust
use tomoyo_wasm_sdk::*;

struct MyWasm;
impl TomoyoWasmPlugin for MyWasm {
    fn query(ctx: &QueryContext) -> Vec<ResultItem> {
        let text = ctx.input_or("WASM");
        vec![ResultItem::plugin("w:1", "dev.community.my-wasm", format!("Sandboxed: {text}"), "Copy")
            .with_copy(text)
            .with_action(ActionSpec::copy(text))]
    }
}

export_tomoyo_wasm_plugin!(MyWasm);
```

### Option D — Ephemeral WebView (`webview`)

```bash
tomoyo-cli new my-ui --lang webview --dir ~/tomoyo-plugins
cd ~/tomoyo-plugins/my-ui
tomoyo-cli verify .
tomoyo-cli dev . --devtools
```

Scaffolded WebView plugins include [`tomoyo.d.ts`](tomoyo.d.ts) locally for VS Code autocomplete across:
- `window.tomoyo.onEnter((action) => ...)` — receives `{ code, type: 'text', payload }` on load and reactivation (`type` is currently always `'text'`).
- `window.tomoyo.callPlugin(method, params)` — **Protocol v3** Hybrid RPC invoking `tomoyo/call` on the plugin's own STDIO/WASM backend (45s timeout; 120s for `install_ppocr_models`).
- `window.tomoyo.db` / `window.tomoyo.dbStorage` — synchronous in-memory snapshot persisted asynchronously as **JSON** at `<data_dir>/plugin-data/<safe_id>.json` (capped at **2,000 docs/plugin**; **not** SQLite).
- `window.tomoyo.isDarkColors()`, `copyText(text)`, `togglePinTopmost()`, `openExternal(url)`, `openPath(path)`, `close()`.

### Test & Package Any Runtime

```bash
tomoyo-cli dev . --once --exec greet --data "world"
tomoyo-cli dev . --once --call ping --data '{"ok":true}'
tomoyo-cli dev . --once --event hotkey_triggered
tomoyo-cli pack .          # produces reproducible .zip + SHA-256 + registry snippet
tomoyo-cli doctor          # checks host environment, SDKs & plugin health
```

---

## 3. Protocol v3 Capabilities (`tomoyo-plugin.toml`)

See [`docs/PLUGIN_PROTOCOL.md`](PLUGIN_PROTOCOL.md) for the full schema:

- **`[ui]` + `tomoyo/call`**: Attach an ephemeral WebView UI to a STDIO/WASM backend and call it via `await window.tomoyo.callPlugin(method, params)`.
- **`[[hotkeys]]`**: Kernel-governed global shortcuts with conflict rescue, fullscreen avoidance, and optional UIA-first `capture_selection = true` (`permissions = ["selection_read"]`).
- **`[[tray_actions]]`**, **`[[file_actions]]`**, **`[[text_actions]]`**: Native entry points in the system tray, launcher Tab menu, and Super Panel.
- **`[[settings]]`**: Auto-rendered in **Settings Center → Plugins** with `text` / `bool` / `number` / `select` / `secret` (OS-encrypted vault: DPAPI on Windows, Secret Service / local encrypted store on Linux) / `hotkey` / `dir` / `file`.
- **`events = ["clipboard_text", "clipboard_image", "hotkey_triggered"]`**: Opt-in event hooks dispatched only to enabled subscribed plugins.

---

## 4. uTools Compatibility Summary

Setting `utools_compat = true` exposes a pure-frontend `window.utools` bridge covering `onPluginReady`, `onPluginEnter` (`type: 'text'`), `onPluginOut` (once-guarded across `close`/`outPlugin`/`hideMainWindow`/`hideMainWindowPasteText`, `pagehide`, `visibilitychange`, and best-effort OS close hooks), DOM `setSubInput` helpers, `copyText`, `hideMainWindowPasteText`, `shellOpenExternal`/`shellOpenPath`, platform checks, and **JSON-backed** `db`/`dbStorage` (`<data_dir>/plugin-data/<safe_id>.json`, **2,000 docs/plugin** cap — *not* SQLite).

- **Not supported:** `preload.js`, Node.js `require()`, Electron `ubrowser`/`createBrowserWindow`, `db.promises`/`putAttachment`/`bulkDocs`, `getUser`, screen capture, and input simulation.
- Import an existing manifest with `tomoyo-cli import-utools <dir>`.
- Full API-by-API matrix, migration checklist, and the verified `plugins/example-webview-json` case study: **[`docs/UTOOLS_COMPAT.md`](UTOOLS_COMPAT.md)**.

---

## 5. Contributing to the Community Registry

1. Run `tomoyo-cli verify .` and `tomoyo-cli pack .`.
2. Publish the `.zip` archive (e.g., as a GitHub Release asset) or place standalone plugins under `plugins/`.
3. Open a PR updating [`registry/index.json`](../registry/index.json) with the snippet from `tomoyo-cli pack .` (verified in CI by `tomoyo-cli registry check`).
4. Or file a submission via `.github/ISSUE_TEMPLATE/plugin_submission.yml`.
