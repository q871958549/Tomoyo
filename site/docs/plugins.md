# Tomoyo Launcher Plugin SDKs & Protocol v3

Tomoyo Launcher executes plugins on demand under **Protocol v3** (`protocol_version = 3`) and reaps idle processes automatically so inactive extensions consume **0 MB** resident memory:

1. **Rust STDIO (`stdio_jsonrpc`)** — native compiled binaries via `tomoyo-sdk`
2. **Python / Any Language (`stdio_jsonrpc`)** — newline-delimited JSON-RPC 2.0 on `stdin`/`stdout` (process-group / Job Object isolated)
3. **WASM Sandbox (`wasm`)** — Rust `tomoyo-wasm-sdk` executed in `wasmi` with fuel metering and memory caps
4. **On-Demand WebView (`webview` or hybrid `[ui]`)** — `tomoyo-webview-host` (WebView2 / WebKitGTK 4.1) with `window.tomoyo`, Protocol v3 `callPlugin()` RPC, JSON-backed `db`/`dbStorage`, and optional pure-frontend `window.utools` compatibility

## 1. Your First Plugin in 3 Minutes (`tomoyo-cli`)

```bash
tomoyo-cli new my-plugin --lang rust     # or python | wasm | webview
tomoyo-cli dev ./my-plugin --build --query "hi" --once
tomoyo-cli verify ./my-plugin
tomoyo-cli pack ./my-plugin              # reproducible .zip + SHA-256 + registry snippet
tomoyo-cli doctor                        # inspect environment & plugin health
tomoyo-cli import-utools ./utools-dir    # generate tomoyo-plugin.toml from plugin.json
```

## 2. Rust STDIO Plugin (`tomoyo-sdk`)

```rust
use tomoyo_sdk::*;

struct HelloPlugin;

impl TomoyoPlugin for HelloPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("Hello Plugin", "0.1.0")
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let q = ctx.input_or("world");
        vec![ResultItem::plugin("h:1", "dev.community.hello", format!("Hello {q}"), "Copy")
            .with_copy(q)
            .with_action(ActionSpec::copy(q))]
    }
}

fn main() {
    tomoyo_sdk::run(HelloPlugin);
}
```

## 3. Zero-Dependency Python Plugin (`stdio_jsonrpc`)

Read newline-delimited JSON-RPC 2.0 requests (`tomoyo/handshake`, `tomoyo/query`, `tomoyo/execute`, `tomoyo/event`, `tomoyo/call`, `tomoyo/shutdown`) from `stdin`, write single-line JSON responses to `stdout`, and log diagnostics to `stderr`.

```python
import json, sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    req_id, method, params = req.get("id", 0), req.get("method", ""), req.get("params", {})
    if method == "tomoyo/handshake":
        resp = {"jsonrpc": "2.0", "id": req_id, "result": {"protocol_version": 3, "name": "Py Demo", "version": "0.1.0"}}
    elif method == "tomoyo/query":
        q = (params.get("args") or "").strip() or "world"
        resp = {"jsonrpc": "2.0", "id": req_id, "result": {"items": [{"id": "py:1", "provider_id": "dev.community.py", "title": f"Hello {q}", "category": "plugin", "score": 9500, "actions": [{"id": "copy", "label": "Copy", "kind": {"type": "copy_text", "text": q}}]}]}}
    elif method == "tomoyo/call":
        resp = {"jsonrpc": "2.0", "id": req_id, "result": {"echo": params.get("params")}}
    elif method == "tomoyo/shutdown":
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": req_id, "result": {"ok": True}}) + "\n")
        sys.stdout.flush()
        break
    else:
        resp = {"jsonrpc": "2.0", "id": req_id, "result": {"hide_window": True}}
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
```

## 4. Capability-Sandboxed WASM Plugin (`tomoyo-wasm-sdk`)

```rust
use tomoyo_wasm_sdk::*;

struct WasmToolkit;

impl TomoyoWasmPlugin for WasmToolkit {
    fn query(ctx: &QueryContext) -> Vec<ResultItem> {
        let q = ctx.input_or("WASM");
        vec![ResultItem::plugin("w:1", "dev.community.wasm", format!("Sandboxed: {q}"), "Copy")
            .with_copy(q)
            .with_action(ActionSpec::copy(q))]
    }
}

export_tomoyo_wasm_plugin!(WasmToolkit);
```

```bash
cargo build --target wasm32-unknown-unknown --release
```

## 5. WebView Storage & uTools Compatibility

- WebView `db` and `dbStorage` are backed by per-plugin **JSON files** at `<data_dir>/plugin-data/<safe_id>.json` (capped at **2,000 docs/plugin**, **not** SQLite).
- Hybrid `[ui]` plugins can invoke their own STDIO/WASM backend via `await window.tomoyo.callPlugin(method, params)` (Protocol v3 `tomoyo/call`).
- Setting `utools_compat = true` bridges pure-frontend `window.utools` calls (`onPluginReady`, `onPluginEnter` with `type: 'text'`, once-guarded `onPluginOut`, DOM `setSubInput`, `copyText`, `hideMainWindowPasteText`, `shellOpenExternal`/`shellOpenPath`, platform checks, JSON `db`/`dbStorage`).
- **Unsupported:** `preload.js`, Node.js `require()`, Electron `ubrowser`/`createBrowserWindow`, `db.promises`/`putAttachment`/`bulkDocs`, `getUser`, screen capture, and input simulation.
- See the full matrix and `plugins/example-webview-json` case study in [`docs/UTOOLS_COMPAT.md`](https://github.com/q871958549/Tomoyo/blob/main/docs/UTOOLS_COMPAT.md).

## 6. Protocol v3 Manifest (`tomoyo-plugin.toml`)

Protocol v3 builds on v1/v2 with Hybrid `[ui]` + `tomoyo/call` RPC, `[[tray_actions]]`, `[[file_actions]]`, `[[text_actions]]`, `[[hotkeys]]` (including UIA-first `capture_selection` with `selection_read`), `events` (`clipboard_text`, `clipboard_image`, `hotkey_triggered`), and `[[settings]]` (`text`, `bool`, `number`, `select`, `secret` OS-encrypted vault, `hotkey`, `dir`, `file`). See [`docs/PLUGIN_PROTOCOL.md`](https://github.com/q871958549/Tomoyo/blob/main/docs/PLUGIN_PROTOCOL.md) and [`docs/PLUGIN_DEV_GUIDE.md`](https://github.com/q871958549/Tomoyo/blob/main/docs/PLUGIN_DEV_GUIDE.md).
