//! Protocol v3 3-minute starter templates for `python`, `rust`, `wasm`, and `webview` plugins.

pub(crate) fn python_manifest(name: &str, slug: &str) -> String {
    format!(
        r#"id = "dev.community.{slug}"
name = "{name}"
version = "0.1.0"
description = "Custom Tomoyo Protocol v3 Python plugin"
author = "You"
license = "MIT"

[runtime]
kind = "stdio_jsonrpc"
command = "python3"
args = ["-u", "main.py"]

[triggers]
keywords = ["{slug}"]

[resources]
max_memory_mb = 64
idle_timeout_secs = 45

# Declarative settings rendered automatically in Settings Center:
[[settings]]
key = "prefix"
label = "Greeting Prefix"
description = "Shown before query text"
type = "text"
default = "Hello"
"#
    )
}

pub(crate) fn python_main(name: &str, slug: &str) -> String {
    format!(
        r#"import json, sys

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    req = json.loads(line)
    rid, method, params = req.get("id", 0), req.get("method", ""), req.get("params", {{}})
    if method == "tomoyo/handshake":
        res = {{"protocol_version": 3, "name": "{name}", "version": "0.1.0"}}
    elif method == "tomoyo/query":
        q = (params.get("args") or "").strip() or "world"
        prefix = (params.get("plugin_settings") or {{}}).get("prefix") or "Hello"
        title = f"{{prefix}}, {{q}}!"
        res = {{"items": [{{
            "id": "{slug}:1",
            "provider_id": "dev.community.{slug}",
            "title": title,
            "subtitle": "From {name} Python plugin (Protocol v3)",
            "category": "plugin",
            "score": 9500,
            "icon": {{"kind": "monogram", "value": "PY"}},
            "badge": "PY",
            "copy_text": title,
            "actions": [
                {{"id": "copy", "label": "Copy", "shortcut": "Enter", "kind": {{"type": "copy_text", "text": title}}}},
                {{"id": "ping", "label": "Run tomoyo/execute", "kind": {{"type": "plugin_execute", "plugin_id": "dev.community.{slug}", "action_id": "ping", "payload": {{"text": title}}}}}}
            ]
        }}]}}
    elif method == "tomoyo/execute":
        txt = (params.get("payload") or {{}}).get("text") or "ok"
        res = {{"hide_window": False, "toast": f"Executed {slug}: {{txt}}"}}
    elif method == "tomoyo/event":
        ev = params.get("event", "")
        res = {{"hide_window": False, "toast": f"Event received: {{ev}}"}}
    elif method == "tomoyo/call":
        rpc_method = params.get("method", "")
        res = {{"ok": True, "method": rpc_method, "echo": params.get("params")}}
    elif method == "tomoyo/shutdown":
        sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": rid, "result": {{"ok": True}}}}) + "\n")
        sys.stdout.flush()
        break
    else:
        res = {{"hide_window": True}}
    sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": rid, "result": res}}) + "\n")
    sys.stdout.flush()
"#
    )
}

pub(crate) fn rust_manifest(name: &str, slug: &str) -> String {
    format!(
        r#"id = "dev.community.{slug}"
name = "{name}"
version = "0.1.0"
description = "Native Rust Protocol v3 Tomoyo plugin"
author = "You"
license = "MIT"

[runtime]
kind = "stdio_jsonrpc"
command = "tomoyo-plugin-{slug}"
args = []

[triggers]
keywords = ["{slug}"]

[resources]
max_memory_mb = 32
idle_timeout_secs = 45

[[settings]]
key = "uppercase"
label = "Uppercase Output"
type = "bool"
default = false
"#
    )
}

pub(crate) fn rust_main(name: &str, slug: &str) -> String {
    format!(
        r#"use tomoyo_sdk::*;

struct MyPlugin;
impl TomoyoPlugin for MyPlugin {{
    fn meta(&self) -> PluginMeta {{
        PluginMeta::new("{name}", "0.1.0")
    }}

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {{
        let raw = ctx.input_or("Tomoyo");
        let text = if ctx.setting_bool("uppercase", false) {{ raw.to_uppercase() }} else {{ raw.to_string() }};
        vec![
            ResultItem::plugin("{slug}:1", "dev.community.{slug}", format!("Hello {{text}}!"), "Native Rust STDIO plugin (Protocol v3)")
                .with_monogram("RS")
                .with_badge("RUST")
                .with_copy(&text)
                .with_action(ActionSpec::copy(&text))
                .with_action(ActionSpec::plugin_exec("dev.community.{slug}", "greet", "Execute Hook", serde_json::json!({{ "text": text }})))
                .with_text_preview("{name}", format!("Input: {{raw}}\nOutput: {{text}}")),
        ]
    }}

    fn execute(&self, req: &ExecuteRequest) -> ExecuteResponse {{
        let msg = req.payload.get("text").and_then(|v| v.as_str()).unwrap_or(&req.action_id);
        ExecuteResponse::toast(format!("Executed {{}}: {{msg}}", req.action_id))
    }}

    // Protocol v3 Hybrid WebView <-> Backend RPC (`window.tomoyo.callPlugin`)
    fn call(&self, req: &PluginCallRequest) -> Result<serde_json::Value, String> {{
        match req.method.as_str() {{
            "ping" => Ok(serde_json::json!({{ "pong": true, "protocol_version": PROTOCOL_VERSION }})),
            other => Err(format!("unsupported plugin RPC method `{{other}}`")),
        }}
    }}
}}

fn main() {{
    tomoyo_sdk::run(MyPlugin);
}}
"#
    )
}

pub(crate) fn wasm_manifest(name: &str, slug: &str) -> String {
    format!(
        r#"id = "dev.community.{slug}"
name = "{name}"
version = "0.1.0"
description = "Capability-sandboxed WASM Protocol v3 Tomoyo plugin"
author = "You"
license = "MIT"

[runtime]
kind = "wasm"
module = "plugin.wasm"
max_fuel = 5000000

[triggers]
keywords = ["{slug}"]

[resources]
max_memory_mb = 16
idle_timeout_secs = 30
"#
    )
}

pub(crate) fn wasm_lib(name: &str, slug: &str) -> String {
    format!(
        r#"use tomoyo_wasm_sdk::*;

struct MyWasmPlugin;
impl TomoyoWasmPlugin for MyWasmPlugin {{
    fn query(ctx: &QueryContext) -> Vec<ResultItem> {{
        let text = ctx.input_or("WASM");
        vec![
            ResultItem::plugin("{slug}:1", "dev.community.{slug}", format!("Sandboxed: {{text}}"), "Fuel-metered WASM plugin (Protocol v3)")
                .with_monogram("WSM")
                .with_badge("WASM")
                .with_copy(text)
                .with_action(ActionSpec::copy(text))
                .with_kv_preview("{name}", vec![("Sandbox".into(), "wasmi".into()), ("Protocol".into(), format!("v{{PROTOCOL_VERSION}}")), ("Input".into(), text.into())]),
        ]
    }}
}}
export_tomoyo_wasm_plugin!(MyWasmPlugin);
"#
    )
}

pub(crate) fn webview_manifest(name: &str, slug: &str) -> String {
    format!(
        r#"id = "dev.community.{slug}"
name = "{name}"
version = "0.1.0"
description = "Ephemeral WebView Protocol v3 Tomoyo plugin with window.tomoyo + window.utools API"
author = "You"
license = "MIT"

[runtime]
kind = "webview"
entry = "index.html"
utools_compat = true
width = 860
height = 580

[triggers]
keywords = ["{slug}"]

[resources]
max_memory_mb = 256
idle_timeout_secs = 10
"#
    )
}

pub(crate) fn webview_html(name: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <title>{name}</title>
  <style>
    :root {{ --bg:#f7f8fb; --card:#ffffff; --fg:#141722; --muted:#636b82; --border:#dde2ee; --accent:#6b5ce7; }}
    :root[data-theme="dark"] {{ --bg:#14151e; --card:#1b1d29; --fg:#f3f4f8; --muted:#9aa3bd; --border:#2a2e42; --accent:#7c6af7; }}
    body {{ margin:0; font-family:system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--fg); padding:24px; }}
    .card {{ background:var(--card); border:1px solid var(--border); border-radius:12px; padding:18px; max-width:680px; }}
    .muted {{ color:var(--muted); font-size:13px; }}
    .row {{ display:flex; gap:10px; margin-top:14px; flex-wrap:wrap; }}
    input {{ flex:1; padding:8px 10px; border-radius:8px; border:1px solid var(--border); background:var(--bg); color:var(--fg); }}
    button {{ background:var(--accent); color:#fff; border:0; padding:8px 14px; border-radius:8px; cursor:pointer; font-weight:600; }}
    button.sec {{ background:transparent; color:var(--fg); border:1px solid var(--border); }}
  </style>
</head>
<body>
  <div class="card">
    <h2>{name}</h2>
    <p id="status" class="muted">Protocol v3 ready (0 MB idle RAM — Esc closes window immediately)</p>
    <div class="row">
      <input id="note" type="text" placeholder="Type text saved via tomoyo.dbStorage..." />
      <button onclick="saveAndCopy()">Save &amp; Copy</button>
      <button class="sec" onclick="window.tomoyo && tomoyo.togglePinTopmost()">Pin Window</button>
    </div>
  </div>
  <script>
    // For TypeScript / VS Code autocomplete, see ./tomoyo.d.ts in this folder.
    // Hybrid plugins with a [ui] block can also invoke: await tomoyo.callPlugin("ping", {{}})
    function applyTheme() {{
      const dark = window.tomoyo ? tomoyo.isDarkColors() : true;
      document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    }}
    function saveAndCopy() {{
      const val = document.getElementById('note').value || 'Hello from {name}!';
      if (window.tomoyo) {{
        tomoyo.dbStorage.setItem('last_value', val);
        tomoyo.copyText(val);
        document.getElementById('status').textContent = 'Copied & persisted in tomoyo.dbStorage!';
      }}
    }}
    applyTheme();
    if (window.tomoyo) {{
      const prev = tomoyo.dbStorage.getItem('last_value');
      if (prev) document.getElementById('note').value = String(prev);
      tomoyo.onEnter((action) => {{
        document.getElementById('status').textContent = 'Query: ' + (action.payload || '(empty)') + ' · OS: ' + tomoyo.platform;
      }});
      if (window.utools && utools.onPluginOut) {{
        utools.onPluginOut(() => {{ /* persist draft state before hide/close */ }});
      }}
    }}
  </script>
</body>
</html>
"#
    )
}

pub(crate) fn script_sh_template(title: &str, slug: &str) -> String {
    format!(
        r#"#!/usr/bin/env bash
# @tomoyo.title {title}
# @tomoyo.keyword {slug}
# @tomoyo.description Zero-compile single-file Bash script command
# @tomoyo.mode inline
# @tomoyo.arg query
set -euo pipefail

query="${{TOMOYO_ARG:-${{1:-world}}}}"
[[ -z "$query" ]] && query="world"
printf '%s\t%s\t%s\n' "Hello, $query!" "{title} · Press Enter to copy" "$query"
"#
    )
}

pub(crate) fn script_py_template(title: &str, slug: &str) -> String {
    format!(
        r#"#!/usr/bin/env python3
# @tomoyo.title {title}
# @tomoyo.keyword {slug}
# @tomoyo.description Zero-compile single-file Python script command
# @tomoyo.mode inline
# @tomoyo.arg query
import os, sys

query = (os.environ.get("TOMOYO_ARG") or (sys.argv[1] if len(sys.argv) > 1 else "")).strip() or "world"
print(f"Hello, {{query}}!\t{title} · Press Enter to copy\t{{query}}")
"#
    )
}

pub(crate) fn script_ps1_template(title: &str, slug: &str) -> String {
    format!(
        r#"# @tomoyo.title {title}
# @tomoyo.keyword {slug}
# @tomoyo.description Zero-compile single-file PowerShell script command
# @tomoyo.mode inline
# @tomoyo.arg query
param([string]$Arg = "")

$query = if ($env:TOMOYO_ARG) {{ $env:TOMOYO_ARG }} elseif ($Arg) {{ $Arg }} else {{ "world" }}
Write-Output ("Hello, $query!`t{title} · Press Enter to copy`t$query")
"#
    )
}
