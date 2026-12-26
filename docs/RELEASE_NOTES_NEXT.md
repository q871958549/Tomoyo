# Tomoyo Launcher — Next Release Notes (`v4.1.0` / `v4.0.2` Candidate)

> **Release Posture**: Ready to publish on `main` (**Protocol v3**, zero breaking changes since `v4.0.1`).  
> **Tag & Publication Policy**: No `v*` Git tag or GitHub Release is published automatically; final version selection (`v4.1.0` feature release vs. `v4.0.2` maintenance rollup) awaits explicit user confirmation after daily-driver soak.

---

## Highlights Since `v4.0.1`

### 1. Linux Release Tarball Unpack-Install Fix & E2E Smoke Gate
- Fixed clean-directory tarball installation so `scripts/install-local.sh` seamlessly detects unpacked root binaries (`./tomoyo`, `./tomoyo-capture`, `./tomoyo-webview-host`, `./tomoyo-cli`, and 11 official plugin binaries), `VERSION`, and `assets/tomoyo-icon-transparent.png` without requiring a Cargo workspace or `target/release/`.
- Added `scripts/package-linux-tarball.sh <tag> <arch> <out.tar.gz> --verify`, enforced in both CI (`ci.yml`) and release pipelines (`release.yml`) for `x86_64` and `arm64` clean-unpack verification.

### 2. Wayland 200Hz Capture, Master-Pixel Contract & Scroll Capture Overhaul
- **200Hz Wayland Overlay & Pango Font Cache**: Declared full-surface `wl_surface_set_opaque_region` on GTK3 Wayland fullscreen capture overlays (`realize` / `configure-event` / `size-allocate`), synchronized damage redraws with the GTK frame clock, and cached `PangoFontDescription` handles in an 8-slot UI-thread table to eliminate per-frame compositor blending and font allocation overhead.
- **Linux & Windows Scroll Capture Overhaul**: Built a 30Hz sequential stitcher worker with live docked preview, anti-self-capture handle masking, blank-portal output rejection, interrupted-stream recovery, and `RemoteDesktop` / `XTest` / Win32 wheel auto-scroll stabilization across sparse pages and sticky headers.
- **Master-Pixel Fidelity & Viewport Pin Window**: Enforced zero-loss master-pixel decoding (`check_hygiene.mjs` literal-resize gate) and upgraded Pin windows with a true viewport for tall screenshots, cursor-anchored `Ctrl+Wheel` zoom (snapping pixel-exact at `100%`), `Alt+Wheel` opacity dimming, and global boss-key toggle.

### 3. Remote / Local Dual-State Hotkey Context Machine
- Introduced a focus-driven dual-state (`LocalHost` / `RemoteYield`) hotkey context state machine across Windows (Win32 + WTS session recovery) and Linux (X11 / KDE Wayland) that automatically yields conflicting global shortcuts when remote desktop clients (e.g., RustDesk, RDP, Parsec, Sunshine/Moonlight) hold foreground focus.
- Added instant host-toggle hotkey support, taskbar restore recovery, and remote-capture overlay visibility fixes (removing `CS_DROPSHADOW` and gating `WDA_EXCLUDEFROMCAPTURE` only on self-overlap).

### 4. P0–P3 UX Simplification Across Capture, Launcher & Settings
- **Capture**: Slimmed the screenshot annotation toolbar with a progressive `More` fold, intent-first 3px deadzone drawing, direct arrow-bend handles, and a unified 2-row bilingual Win/Linux scroll-capture HUD.
- **Launcher & Super Panel**: Added dynamic contextual footer shortcut hints, scenario-grouped Command Hub discovery, asynchronous plugin action execution, and shared Win/Linux Super Panel inline translation & pinned Flows.
- **Settings**: Added global instant search across all tabs, a unified Hotkey Hub with live conflict probing, and progressive disclosure for advanced options.

### 5. Five Standalone Workbenches UX Unification
- Unified **Clipboard**, **Translator**, **Notes**, **OCR**, and **Image Merge** around a shared bilingual (`zh` / `en`) keyboard-first `WorkbenchFooter` that dynamically displays 2–4 valid shortcuts for the active state (empty, populated, filtered, or drawer-open).
- Standardized `/` and `Ctrl+F` search focus in Clipboard and Notes, progressive `Esc` layer unpeeling (closing menus, drawers, filters, and zoom stages before exiting), calm single-line empty states free of internal RPC/YAML jargon, and clean disclosures for secondary tools.

### 6. One-Click Workflow Scenario Templates (`Flows 3.5`)
- Added an instant bilingual **One-Click Scenario Templates** gallery in `FlowsTab` with 5 pre-wired, collision-safe workflows backed 1:1 by Rust `FlowStepKind` variants and persisted immediately via `save_flows`:
  1. **Screenshot → OCR → Translate** (`tpl_shot_ocr_zh`)
  2. **Selection → Translate → Copy** (`tpl_sel_tr_clip`)
  3. **Clipboard URL → Markdown Link** (`tpl_clip_md_link`)
  4. **Clipboard Whitespace & Line Cleanup** (`tpl_clip_clean`)
  5. **UUID & Timestamp Quick Generator** (`tpl_uuid_ts`)

### 7. Multi-Device Sync Diff Preview & 5-Snapshot Rollback
- Added automatic bounded configuration snapshots (`<data_dir>/backups/config-<unix_ms>.toml`, retaining the latest 5 snapshots) prior to `set_sync_dir`, `pull_shared_config`, and `push_shared_config`.
- Added 7-section `preview_sync_diff` inspection and path-traversal-guarded `restore_config_snapshot` rollback in `GeneralTab`, wired symmetrically end-to-end (`preview_sync` → `sync_preview_ready`, `restore_sync_snapshot` → `sync_snapshot_restored` + live host reload) with 1:1 Rust/TypeScript IPC parity (`54` commands / `32` events).

---

## Bundle, Binary & Code Hygiene Metrics

| Artifact / Gate | Budget / Ceiling | Current (`main`) | Notes |
| :--- | :--- | :--- | :--- |
| `frontend/dist/settings.html` | `<= 300.0 KB` | **`276.8 KB` (`283,491 B`)** | `-22.4 KB` net even after adding Templates + Sync Diff/Rollback |
| `official-translate/ui/index.html` | `<= 150.0 KB` | **`108.9 KB` (`111,510 B`)** | Single-file Svelte 5 WebView bundle (LF-pinned) |
| `official-clipboard/ui/index.html` | `<= 150.0 KB` | **`115.8 KB` (`118,560 B`)** | Single-file Svelte 5 WebView bundle (LF-pinned) |
| `official-notes/ui/index.html` | `<= 150.0 KB` | **`122.0 KB` (`124,933 B`)** | Single-file Svelte 5 WebView bundle (LF-pinned) |
| `builtin-ocr/ui/index.html` | `<= 150.0 KB` | **`93.6 KB` (`95,879 B`)** | Single-file Svelte 5 WebView bundle (LF-pinned) |
| `official-capture/ui/merge.html` | `<= 150.0 KB` | **`96.6 KB` (`98,945 B`)** | Single-file Svelte 5 WebView bundle (LF-pinned) |
| `tomoyo-capture` (Linux x86_64) | `<= 1.60 MB` (`1,677,721 B`) | **`1.56 MB` (`1,635,040 B`)** | `-35.7 KB` via `&dyn Fn` dedup, shared JSON/sort & `localtime_r` |
| Source line-count ceiling | Hard `<= 450` lines | **100% pass (`0` violations)** | Soft `>380`-line hotspot count reduced from `19/35` to **`17/35`** |

---

## Pre-Release Verification Checklist
- [x] 8/8 `check_hygiene.mjs --check-binaries` gates & 1:1 WebView IPC contract parity (`54` cmds / `32` events)
- [x] `verify-release-readiness.mjs` & `tomoyo-cli registry check` across all `16` plugins in `2` shards
- [x] `package-linux-tarball.sh --verify` clean-directory unpack & `install-local.sh` smoke test
- [x] 5-way CI matrix (`Linux Primary Gate`, `windows-test`, `windows-arm64-check`, `linux-arm64-check`, `macos-core-check`)
