<p align="center">
  <img src="assets/tomoyo-wordmark.png" alt="Tomoyo Launcher" width="680" />
</p>

<p align="center">
  <strong>Open-source, ultra-low-memory native Rust desktop launcher &amp; productivity microkernel (Windows &amp; Linux)</strong>
</p>

<p align="center">
  <a href="README_ZH.md">简体中文</a> ·
  <a href="https://q871958549.github.io/Tomoyo/">Website</a> ·
  <a href="https://github.com/q871958549/Tomoyo/actions/workflows/ci.yml"><img src="https://github.com/q871958549/Tomoyo/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue.svg" alt="License" /></a>
  <img src="https://img.shields.io/badge/version-v4.3.0-7c6af7.svg" alt="Version v4.3.0" />
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20%7C%20Linux%20%7C%20macOS%20ARM64-1793D1.svg" alt="Windows, Linux & macOS ARM64" />
</p>

> **Entity Disambiguation:** **Tomoyo Launcher** (`github.com/q871958549/Tomoyo`) is an open-source user-space Rust desktop launcher and plugin host for Windows and Linux. It is unrelated to the *TOMOYO Linux* kernel Mandatory Access Control (LSM) security module (`tomoyo-tools`), the `siglus_rs` visual novel engine, or the `AsterCass/Tomoyo` Kotlin Multiplatform app.

---

## What’s new in v4.3.0

[Download v4.3.0](https://github.com/q871958549/Tomoyo/releases/tag/v4.3.0) · [Release notes](docs/RELEASE_NOTES_NEXT.md)

- **Inline Todo Loop, MCP 60 s Warm Pool & Local Import**: Check off Markdown todos directly from `hub #todo`, append daily notes from the Super Panel, reuse up to 4 STDIO MCP sessions with 60 s idle eviction (`0 MB` idle), and import local Cursor/Windsurf/Antigravity/Claude MCP configs in one click.
- **Conditional Branching Flows**: Compose `if_regex` / `else_branch` pipelines with `!` negation, fallback recovery, status-tagged dry-run traces, and the new `tpl_smart_clip_route` scenario template.
- **5.01 MB Microkernel, 160 KB Settings, Linux Watchdog & macOS ARM64 DMG**: Cut `tomoyo` to **5.01 MB** and `settings.html` by **45.5%** (`160.0 KB`), added `systemd --user` 300 ms self-healing, pure-Wayland `evdev` / Portal config, automated `macos-arm64.dmg` + Homebrew Cask manifest sync, and `tomoyo-cli doctor --repair-assets`.

- Drag an image pin to move it. Press `M` to switch to a thumbnail and back, or double-click in normal mode to close it.
- Press `T` for text selection, or hold `Shift` and drag. Use `Ctrl+C` to copy selected text. Press `Shift+O` to recognize and copy all text in the image.
- With no text selected, `Ctrl+C` copies the original image and `Ctrl+Shift+C` copies the current view.

- Search Settings for a shortcut or its current binding and press Enter to focus the control. Right-click a tool under More in the capture toolbar to keep it visible.
- Add **Capture text and open translator** and enter `flow shotzh` in the launcher. Copy the source, copy a translation or save a note. Press `Ctrl+Shift+Enter` to copy the preferred translation once it arrives. Newer clipboard content is preserved.
- Check the tray for local shortcut status during a remote session. Toggle with `Ctrl+Alt+Space` by default or use the tray for a single local capture. Delivery depends on the remote client and host.

## What You Feel in the First 30 Seconds

No account, no login wall, no Electron resident bloat. Four daily workflows ready out of the box:

1. **Instant Everything Search &amp; Sidebar Filters** — Fuzzy, Pinyin, and heteronym app launching paired with native Voidtools **Everything 1.4/1.5a** `WM_COPYDATA` IPC on Windows and `fd` + `plocate` on Linux. Category sidebar filters expand when results grow, with bounded live previews beside the list.
2. **Screenshot, Annotate, Pin, Scroll Capture, Record &amp; Image Merge** — Multi-DPI region capture with smooth vector curves, `F3` floating desktop pins (with boss-key toggle), vertical/horizontal scroll stitching, MP4/GIF region recording, and image merge — all in an on-demand native helper that exits to **0 MB** idle.
3. **Offline PP-OCRv4 &amp; Multi-Engine Parallel Translation** — Offline WinRT / Tesseract 5 and optional **PP-OCRv4 Mobile ONNX** text recognition with interactive box overlays and TSV table copy, wired straight into parallel translation (Google, MyMemory + Youdao, DeepL, OpenAI-compatible, local Ollama) with DPAPI/`libsecret` encrypted keys.
4. **Local Clipboard, Open Notes &amp; AI Knowledge Base** — SQLite clipboard history with Paste Stack and privacy exclusions, open `.md` + YAML frontmatter notes (`[[wikilinks]]`, `@todo`, `#tags`), and a local-first AI assistant (Ollama / OpenAI-compatible + optional STDIO MCP).

---

## Interface Showcase

<p align="center">
  <img src="assets/screenshots/hero-search-preview.png" alt="Tomoyo Launcher instant search, category sidebar, and live preview" width="840" /><br/>
  <sub><strong>Everything / fd+plocate search + category sidebar + live preview</strong> · Pure-Rust 2x2 SDF + Win32 ClearType GDI / Cairo+Pango (no Electron, no Direct2D/WARP)</sub>
</p>

<table>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-ocr-overlay.png" alt="Offline PP-OCRv4 text recognition and table TSV copy" width="100%" /><br/>
      <strong>Offline PP-OCRv4 + Interactive Box Overlay + TSV</strong><br/>
      <sub>Click-to-proofread regions, clean mixed CJK/ASCII text, and copy tables straight to spreadsheets</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-scroll-capture.png" alt="Native screenshot and scroll capture with adaptive preview" width="100%" /><br/>
      <strong>Scroll Capture · Adaptive Live Preview</strong><br/>
      <sub>Vertical/horizontal overlap stitching, 5-step <code>Ctrl+Z</code> undo, and anti-cursor-fight pause</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-toolbox-workbench.png" alt="On-demand multi-engine parallel translation workbench" width="100%" /><br/>
      <strong>Multi-Engine Parallel Translation Workbench</strong><br/>
      <sub>On-demand Svelte 5 WebView (Google, MyMemory/Youdao, DeepL, OpenAI, Ollama) · exits to 0 MB on close</sub>
    </td>
    <td align="center" width="50%">
      <img src="assets/screenshots/feature-settings-hotkeys.png" alt="Settings Center and global hotkey conflict doctor" width="100%" /><br/>
      <strong>Settings Center &amp; Global Hotkey Doctor</strong><br/>
      <sub>Conflict attribution, priority override, and automatic fullscreen game / remote-desktop yield</sub>
    </td>
  </tr>
</table>

<sub>*Note: UI screenshots above are illustrative previews rendered from Tomoyo Launcher workflows; exact measured budgets are listed below.*</sub>

---

## Verified Architecture &amp; Resource Budgets

- **Pure-Rust 2x2 SDF Native Rendering**: Draws the launcher shell with pure-Rust 2x2 signed-distance-field anti-aliasing plus **Win32 ClearType GDI** on Windows and **Cairo + Pango** on Linux (zero Electron, `tokio`, `reqwest`, `tauri`, `wry`, or `d3d10warp`).
- **Low Resident Microkernel**: Hibernates on hide via buffer release, SQLite `shrink_memory`, and `mimalloc` collection — **Windows Working Set ~1.5 MB / Hibernated Private Commit ~22 MB** (historical `v2.2.6` baseline: 1.50–1.52 MB WS, 22.03 MB Private Commit; enforced `--strict-budget` ceilings: WS &le; 2.0 MB, Private &le; 28.0 MB Win / &le; 45.0 MB Linux).
- **0 MB Idle Child Processes**: Heavy panels (`tomoyo-webview-host` on WebView2 / WebKitGTK 4.1) and utilities (`tomoyo-capture`, all `tomoyo-plugin-*` STDIO workers) run in short-lived isolated processes and exit completely to **0 MB** resident RAM when idle.
- **8 Automated Hygiene Gates (`scripts/check_hygiene.mjs --check-binaries`)**: Enforces all source files &le; 450 lines (soft ratchet &le; 35 files &gt; 380 lines), zero forbidden Rust/npm dependencies, zero Direct2D/WARP or literal pixel bounds, frontend bundle caps, 1:1 IPC parity (52 commands / 56 `HostMessage` variants, 30/30 `HostEvent`s), LF/cross-OS worker parity, 6/6 `happy-dom` Svelte 5 boot checks, and 13 release binary size ceilings.
- **Protocol v3 &amp; 4 Public Crates**: Backward-compatible JSON-RPC 2.0 + Hybrid WebView RPC (`PROTOCOL_VERSION = 3`, `WASM_ABI_VERSION = 2`) with 4 crates (`tomoyo-protocol`, `tomoyo-everything`, `tomoyo-sdk`, `tomoyo-wasm-sdk`).

| Release Binary (`v4.0.1`) | Measured Windows x64 | Enforced Ceiling (Win / Linux) |
|---|---|---|
| `tomoyo` (microkernel) | 5.30 MB | &le; 5.80 MB / &le; 6.20 MB |
| `tomoyo-webview-host` (6 Svelte 5 UIs) | 3.61 MB (0 MB idle) | &le; 4.20 MB |
| `tomoyo-capture` (screenshot, pin, scroll, record) | 1.47 MB (0 MB idle) | &le; 1.60 MB |
| `tomoyo-plugin-clipboard` (embedded SQLite) | 2.08 MB (0 MB idle) | &le; 2.50 MB |
| Other 9 official STDIO plugins (each) | 0.38–0.72 MB (0 MB idle) | &le; 0.80 MB |

See [Benchmarks &amp; 8-Gate Hygiene](site/docs/benchmarks.md) for the full breakdown, including historical Linux `v2.3.0` measurements.

---

## 12 Official Plugins (+ 4 Reference Examples)

All plugins are listed in the sharded open registry (`registry/index.json`: 12 official + 4 example = 16 plugins) and can be toggled individually without bloating the core:

| Plugin | ID | Runtime | Purpose |
|---|---|---|---|
| **Offline OCR** | `dev.tomoyo.ocr` | STDIO | WinRT / Tesseract 5 + optional PP-OCRv4 ONNX text &amp; TSV table extraction |
| **Local AI Assistant** | `dev.tomoyo.ai` | STDIO | Local Ollama / OpenAI-compatible Q&amp;A, summarize, debug, regex/command gen, MCP |
| **Capture, Pin &amp; Record** | `dev.tomoyo.capture` | STDIO | Region capture, vector annotate, scroll stitch, `F3` pin, MP4/GIF record, merge |
| **Clipboard Center** | `dev.tomoyo.clipboard` | STDIO | SQLite clipboard history, Paste Stack, image/file capture, tags &amp; privacy rules |
| **DevTools Swiss Knife** | `dev.tomoyo.devtools` | WASM | Zero-permission timestamps, Base64/URL, JWT, UUID &amp; Cron helper (16 MB sandbox) |
| **Quiet.md Editor** | `dev.tomoyo.markdown-editor` | STDIO | Dedicated WYSIWYG Markdown editor powered by open-source `s1dashu/quiet-md` |
| **Quick Notes** | `dev.tomoyo.notes` | STDIO | Local-first `.md` + YAML frontmatter notes, `@todo`/`#tag`, `[[wikilinks]]` |
| **Git Projects** | `dev.tomoyo.projects` | STDIO | Zero-subprocess `.git/HEAD` scanner to jump into repos, editors, or terminals |
| **Regex Lab** | `dev.tomoyo.regex` | WASM | Zero-permission regex tester with capture groups &amp; ReDoS-bounded backtracking |
| **SSH Quick Connect** | `dev.tomoyo.ssh` | STDIO | Read-only `~/.ssh/config` parser (`Include` aware, never reads private keys) |
| **Parallel Translator** | `dev.tomoyo.translate` | STDIO | Google, MyMemory + Youdao, DeepL, OpenAI-compatible &amp; Ollama with wordbook |
| **Window Layout** | `dev.tomoyo.winlayout` | STDIO | Cross-platform split/grid/focus presets (Win32 / KWin 6 Wayland / Hyprland / Sway) |

Reference examples cover every runtime: Rust (`example-hello`), Python (`example-python`), WASM (`example-wasm`), and WebView with baseline `window.utools` compat (`example-webview-json`).

---

## Common Shortcuts &amp; Commands

| Shortcut / Input | Action |
|---|---|
| `Alt+Space` / `Esc` | Summon launcher · two-stage silent clear &amp; hide |
| `Ctrl+Tab` / `Ctrl+1..9` | Cycle category sidebar filters · `@tag` inline filter |
| `f <query>` | Everything (Windows) / `fd` + `plocate` (Linux) full-disk search |
| `F1` / `Alt+S` / `F3` | Region &amp; scroll capture · toggle floating desktop pin |
| `Alt+T` / `fy <text>` | Selection &amp; multi-engine parallel translation |
| `Alt+V` / `cb` | Clipboard history, Paste Stack &amp; workbench |
| `note` / `bw` | Local Markdown quick notes workbench |
| `ai` / `ask` / `kb` | Local AI assistant &amp; knowledge base |
| `Ctrl+,` / `:stats` | Settings Center · inspect memory, handles &amp; active plugins |

---

## Install &amp; Build from Source

Download signed/attested releases from [GitHub Releases](https://github.com/q871958549/Tomoyo/releases) (each release includes `SHA256SUMS.txt` and SLSA Build Provenance):

| Platform | Recommended Artifact | Notes |
|---|---|---|
| **Windows 10 / 11 (x64)** | `Tomoyo-v*-windows-x64-setup.exe` | Zero-UAC installer (Full Suite or Minimal Core profile) |
| **Windows 10 / 11 (x64 portable)** | `Tomoyo-v*-windows-x64-portable.zip` | Unzip and run anywhere |
| **Windows 11 (ARM64)** | `Tomoyo-v*-windows-arm64-portable.zip` | Native ARM64 portable archive |
| **Linux (x86_64)** | `Tomoyo-v*-linux-x86_64.tar.gz` | Extract and run `./scripts/install-local.sh` |
| **Linux (ARM64)** | `Tomoyo-v*-linux-arm64.tar.gz` | Native Linux ARM64 desktop archive |

Package managers: Winget (`TomoyoContributors.Tomoyo`), Scoop (`packaging/scoop/tomoyo.json`), and Arch/AUR (`packaging/linux/aur-tomoyo-launcher/`).

```bash
cd frontend && npm ci && npm run build && cd ..
cargo build --release --workspace
node scripts/check_hygiene.mjs --check-binaries
```

---

## Documentation

- [Architecture Overview](docs/ARCHITECTURE.md) · [Plugin Protocol v3](docs/PLUGIN_PROTOCOL.md) · [Plugin Dev Guide](docs/PLUGIN_DEV_GUIDE.md) · [uTools Compatibility](docs/UTOOLS_COMPAT.md)
- [Launcher Comparison](site/docs/comparison.md) · [Benchmarks &amp; 8-Gate Hygiene](site/docs/benchmarks.md) · [Coding Standards](docs/CODING_STANDARDS.md)
- [Distribution &amp; SLSA Trust](docs/DISTRIBUTION.md) · [Release Signing &amp; Profiles](docs/RELEASE_SIGNING.md) · [llms.txt](llms.txt)

Dual-licensed under **MIT OR Apache-2.0** ([LICENSE-MIT](LICENSE-MIT) | [LICENSE-APACHE](LICENSE-APACHE)).
