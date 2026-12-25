# uTools Compatibility Guide (`window.utools`)

Tomoyo Launcher provides a **lightweight, pure-frontend `window.utools` compatibility bridge** inside `tomoyo-webview-host` when a plugin sets `utools_compat = true` under `[runtime]` (or `[ui]`) in `tomoyo-plugin.toml`.

> **Honest Scope:** Tomoyo Launcher is a **native Rust launcher**, not an Electron runtime. Only pure HTML/CSS/JS frontends work via `window.utools`. Node.js APIs, `preload.js`, Electron windows, cloud accounts, and PouchDB attachments are **not** supported. For native OS access, pair your WebView UI with a Protocol v3 STDIO/WASM backend via [`window.tomoyo.callPlugin()`](tomoyo.d.ts).

---

## 1. Compatibility Matrix (`window.utools`)

Statuses:
- **Full** — matches expected pure-frontend behavior and return shape.
- **Partial** — implemented with important behavioral or lifecycle differences noted below.
- **Unsupported** — not implemented (undefined on `window.utools`; calls will throw if unguarded).

### Lifecycle & Events

| API | Status | Actual Tomoyo Implementation & Caveats |
|---|---|---|
| `onPluginReady(cb)` | **Full** | Fires once on `DOMContentLoaded` before `onPluginEnter`. |
| `onPluginEnter(cb)` | **Partial** | Receives `{ code: pluginId, type: 'text', payload: initialQuery }` on `DOMContentLoaded` and on single-instance reactivation (`window.tomoyo.__reactivate(nextQuery)`). **Caveat:** `type` is currently always `'text'`; `'img'`, `'files'`, `'regex'`, and `'over'` payloads are not emitted yet. |
| `onPluginOut(cb)` | **Partial** | Receives `(isKill: boolean)`. Fired synchronously before `window.tomoyo.close()`, `utools.outPlugin()`, `utools.hideMainWindow()`, and `utools.hideMainWindowPasteText()`; also wired to `pagehide` (`isKill = true`), `document` `visibilitychange` when `visibilityState === 'hidden'` (`isKill = false`), and best-effort host close hooks (`WM_CLOSE` on Windows, `delete-event` on Linux) calling `window.tomoyo.__firePluginOut()`. Guarded to fire **once** per active session (re-entrancy safe); reset when `visibilityState === 'visible'` or on `__reactivate`. OS close teardown is asynchronous, so persist critical edits eagerly via `db` / `dbStorage`. |

### Sub-Input Bar

| API | Status | Actual Tomoyo Implementation & Caveats |
|---|---|---|
| `setSubInput(onChange, placeholder?, isFocus?)` | **Partial** | Prepends an in-page sticky DOM input (`#__tomoyo_sub_input_bar__`) to `document.body` rather than rendering a native launcher header input. Always returns `true`. |
| `removeSubInput()` | **Partial** | Removes `#__tomoyo_sub_input_bar__` from the DOM. Always returns `true`. |
| `setSubInputValue(val)` | **Partial** | Sets the DOM input value and dispatches an `input` event. Always returns `true`. |

### Window, Clipboard, Shell & Platform

| API | Status | Actual Tomoyo Implementation & Caveats |
|---|---|---|
| `copyText(text)` | **Full** | Writes UTF-8 text to the OS clipboard via native host IPC (`copy_text`). Always returns `true`. |
| `hideMainWindow()` | **Partial** | Calls `window.tomoyo.close()`, which **terminates** the ephemeral WebView host process (0 MB idle RAM) instead of hiding a resident window. Fires `onPluginOut(true)` first. |
| `hideMainWindowPasteText(text)` | **Full** | Copies `text`, fires `onPluginOut(true)`, hides the host window, replays `Ctrl+V` into the previous foreground window (`SendInput` on Windows; `wtype` / `xdotool` on Linux), and closes the host. Always returns `true`. |
| `outPlugin()` | **Partial** | Calls `window.tomoyo.close()` (closes the ephemeral WebView process immediately). Fires `onPluginOut(true)` first. |
| `shellOpenExternal(url)` | **Full** | Validates URL safety (`is_safe_http_url`) and opens via `ShellExecuteW` (Windows) or `xdg-open` (Linux). Non-HTTP(S) URLs are ignored. |
| `shellOpenPath(path)` | **Full** | Verifies `Path::exists()` and opens via OS handler (respects configured file manager for directories on Windows). |
| `showNotification(body)` | **Partial** | **Stub:** logs `console.info('[tomoyo notification]', body)` only. Does **not** raise an OS notification toast. |
| `isDarkColors()` | **Full** | Returns `true` when Tomoyo theme is not `light` (covers `dark` and `midnight`). |
| `isWindows()` | **Full** | Compile-time target OS check (`cfg!(windows)`). |
| `isMacOs()` | **Full** | Compile-time target OS check (`cfg!(target_os = "macos")`). |
| `isLinux()` | **Full** | Compile-time target OS check (`cfg!(target_os = "linux")`). |

### Local Storage (`db` & `dbStorage`)

> **Storage Backend Fact Check:** `db` and `dbStorage` are **NOT SQLite** and **NOT PouchDB/LevelDB**. Both are backed by a per-plugin **JSON file** at:
> - **Windows:** `%LOCALAPPDATA%\Tomoyo\plugin-data\<safe_id>.json`
> - **Linux:** `$XDG_DATA_HOME/tomoyo/plugin-data/<safe_id>.json` (or `~/.local/share/tomoyo/plugin-data/<safe_id>.json`)
> - **Override:** `$TOMOYO_DATA_DIR/plugin-data/<safe_id>.json`
>
> Here `<safe_id>` replaces any character outside `[A-Za-z0-9-_.]` with `_`. On startup, the entire JSON map is injected into the WebView as an in-memory snapshot (`_store`). Writes post `db_put` / `db_remove` asynchronously to the host, which writes `<safe_id>.json.tmp` and atomically renames it into place. **Hard cap: 2,000 documents per plugin** (`MAX_DOCS_PER_PLUGIN = 2000`); inserting a new key at capacity evicts the first key in the JSON map.

| API | Status | Actual Tomoyo Implementation & Caveats |
|---|---|---|
| `db.put(doc)` | **Partial** | Requires `doc._id` (string). Assigns synthetic `_rev` (`<n>-tomoyo`) with **no conflict detection** (never returns HTTP 409 conflicts). Shares the **2,000 docs/plugin** cap. |
| `db.get(id)` | **Full** | Returns a deep-cloned object from the in-memory snapshot, or `null` if missing. |
| `db.remove(docOrId)` | **Partial** | Accepts an ID string or `{ _id }`. Returns `{ id, ok: true }` or `{ id, error: true, message: 'not_found' }`. Does not validate `_rev` or keep tombstones. |
| `db.allDocs(key?)` | **Partial** | Supports omitted (all docs), `string` (ID prefix match), or `string[]` (exact ID list). Returns an array of deep-cloned docs; PouchDB option objects (`include_docs`, `startkey`, `endkey`, `limit`) are **not** supported. |
| `dbStorage.setItem(key, value)` | **Full** | Persists `{ _id: '__kv:' + key, value }` in `db` (counts toward the **2,000 docs/plugin** cap). |
| `dbStorage.getItem(key)` | **Full** | Reads `db.get('__kv:' + key)?.value ?? null`. |
| `dbStorage.removeItem(key)` | **Full** | Deletes `__kv:<key>` from `db`. |

### Built-In WebView Shortcuts

- **`Ctrl+Shift+T`** — toggles window topmost pin (`window.tomoyo.togglePinTopmost()`).
- **`Esc`** — closes the WebView host window when `!event.defaultPrevented` (invokes `onPluginOut(true)` before exit).

---

## 2. Explicitly Unsupported APIs

The following uTools / Electron / Node.js surfaces are **intentionally absent** in Tomoyo Launcher to preserve zero idle bloat and sandbox safety:

| Category | Unsupported APIs | Recommended Tomoyo Alternative |
|---|---|---|
| **Preload & Node.js** | `preload.js`, `window.exports`, `require()`, `fs`, `path`, `child_process`, `os`, `Buffer`, `process` | Move privileged logic to a **Protocol v3** STDIO (Rust/Python/Go/Node) or WASM backend and call it via `await window.tomoyo.callPlugin(method, params)`. |
| **Electron Windows & Browser Automation** | `ubrowser`, `createBrowserWindow`, `getDisplayNearestPoint`, `getAllDisplays`, `getCursorScreenPoint`, `inPlugin`, `isInBeta`, `sendInputEvent` | Keep UI single-window; run headless automation from a backend binary if needed. |
| **Advanced DB & Cloud Sync** | `db.promises`, `db.putAttachment`, `db.getAttachment`, `db.getAttachmentType`, `db.bulkDocs`, `db.post`, `db.dumpDb`, `db.cryptoStorage`, `db.replicateStateFromCloud`, `_rev` conflict checks | Use synchronous `db` / `dbStorage` for small configs (`<= 2,000` JSON docs), or store large/binary datasets in a backend STDIO plugin (e.g., SQLite / filesystem). |
| **Account & Monetization** | `getUser`, `isPurchasedUser`, `fetchUserServerTemporaryToken`, `fetchUserPayments`, `openPurchase`, `getNativeId`, `getLocalId` | Tomoyo Launcher requires no account/login; use `[[settings]]` with `type = "secret"` (OS-encrypted vault) for user API keys. |
| **Screen Capture & Input Simulation** | `screenCapture`, `screenColorPick`, `simulateKeyboardTap`, `simulateMouseMove`, `simulateMouseClick`, `simulateMouseDoubleClick`, `simulateMouseRightClick` | Use Tomoyo's built-in `tomoyo-capture` / OCR workflows or delegate to a backend process with explicit permissions. |
| **Extended Clipboard / Shell / Dialogs** | `copyImage`, `copyFile`, `getCopyedFiles`, `getPath`, `getFileIcon`, `showOpenDialog`, `showSaveDialog`, `showMessageBox`, `shellBeep`, `shellShowItemInFolder`, `startDrag`, `setExpendHeight`, `findInPage`, `stopFindInPage`, `redirect`, `setFeature`, `removeFeature`, `getFeatures`, `getCurrentFolderPath`, `getCurrentBrowserUrl`, `readCurrentFolderPath`, `readCurrentBrowserUrl`, `hideMainWindowTypeString`, `hideMainWindowPasteImage`, `hideMainWindowPasteFile`, `subInputFocus`, `subInputSelect`, `subInputBlur`, `getAppName`, `getAppVersion`, `isDev` | Use `window.tomoyo.*` (`theme`, `platform`, `version`, `pluginId`, `initialQuery`, `togglePinTopmost`) or Protocol v3 manifest declarations (`[[file_actions]]`, `[[text_actions]]`, `[[settings]]` with `type = "dir" \| "file"`). |

---

## 3. Pure-Frontend Migration Checklist

1. **Generate `tomoyo-plugin.toml`** from an existing uTools folder containing `plugin.json`:
   ```bash
   tomoyo-cli import-utools ./my-utools-plugin
   ```
   This sets `kind = "webview"`, `utools_compat = true`, copies `pluginName` / `description` / `version` / `author` / `main`, and maps `features[].cmds` into `[triggers].keywords`.
2. **Check for unsupported dependencies:** search your source for `preload`, `require(`, `ubrowser`, `createBrowserWindow`, `db.promises`, `putAttachment`, `bulkDocs`, `getUser`, `screenCapture`, and `simulateKeyboardTap`.
3. **Remove or isolate Node/Electron calls:**
   - Pure UI/transform tools (JSON, regex, encoders, calculators, converters): replace with Web APIs or remove dead branches.
   - Local FS / SQLite / CLI / secret-backed tools: add a **Protocol v3** backend (`[runtime]` + `[ui]`) and invoke it via `await window.tomoyo.callPlugin(method, params)`.
4. **Adapt lifecycle & storage assumptions:**
   - Do not rely on `action.type` being `'img'` or `'files'` yet — treat `action.payload` as a query string.
   - Keep `db` + `dbStorage` usage under **2,000 documents** total and avoid binary blobs.
   - Save state on user input or button action rather than assuming `onPluginOut` has unlimited async teardown time when the OS closes the window.
   - Replace `utools.showNotification(...)` with an in-page status banner or toast.
5. **Respect Tomoyo shortcuts & theming:**
   - Do not swallow `Escape` unless dismissing an in-page modal (`e.preventDefault()`).
   - Optionally check `window.tomoyo.isDarkColors()` (or `utools.isDarkColors()`) to match `light` / `dark` / `midnight`.
6. **Verify & install:**
   ```bash
   tomoyo-cli verify ./my-utools-plugin
   tomoyo-cli dev ./my-utools-plugin --devtools
   ```
   Copy the folder into `%LOCALAPPDATA%\Tomoyo\plugins\` (Windows) or `~/.local/share/tomoyo/plugins/` (Linux) and run `:reload` inside Tomoyo.

---

## 4. Verified Case Study: `plugins/example-webview-json`

The repository ships a working reference plugin at [`plugins/example-webview-json/`](../plugins/example-webview-json/) that runs unmodified pure-frontend uTools calls inside Tomoyo's ephemeral WebView host:

- **Manifest** ([`tomoyo-plugin.toml`](../plugins/example-webview-json/tomoyo-plugin.toml)):
  - `id = "dev.tomoyo.example-webview-json"`, `version = "0.2.0"`, `display_mode = "inline"`
  - `[runtime]`: `kind = "webview"`, `entry = "index.html"`, `utools_compat = true`, `width = 920`, `height = 640`
  - `[triggers]`: `keywords = ["json", "utools"]`
  - `[[text_actions]]`: `id = "format_json"`, `match_kinds = ["json"]`, `query_template = "json {text}"`
- **Entry HTML** ([`index.html`](../plugins/example-webview-json/index.html)):
  - Zero Node.js `require()`, zero `preload.js`, zero external CDN dependencies (single self-contained HTML file).
  - Uses only **Full**/**Partial** bridged APIs:
    - `window.utools.onPluginEnter((action) => ...)` to populate the editor from `action.payload`, falling back to saved history or a sample payload.
    - `window.utools.dbStorage.getItem('last_json')` / `setItem('last_json', inputEl.value)` to persist input in `<data_dir>/plugin-data/dev.tomoyo.example-webview-json.json`.
    - `window.utools.copyText(text)` to copy formatted output.
    - `window.utools.outPlugin()` to close the ephemeral WebView host (releasing 100% of WebView memory).
  - Guards `if (window.utools)` so the HTML also opens cleanly in any standalone browser for quick UI iteration.

---

## Related Docs

- [Plugin Developer Guide](PLUGIN_DEV_GUIDE.md)
- [Open Plugin Protocol v3](PLUGIN_PROTOCOL.md)
- [TypeScript Definitions (`tomoyo.d.ts`)](tomoyo.d.ts)
