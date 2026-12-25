# Tomoyo Launcher Release Signing, Core/Suite Profiles & SLSA Provenance

Every official Tomoyo Launcher GitHub Release (`v4.0.1` current baseline, Protocol v3) ships verifiable integrity proofs so users and package managers can audit binaries without trusting third-party mirrors.

## 1. Core vs Suite Distribution Profiles

Since `v3.0.0`, Tomoyo Launcher physically separates the minimal launcher microkernel from optional official productivity plugins (12 official plugins total in `registry/shards/official.json`):

| Profile | Included Binaries & Assets | Use Case |
| --- | --- | --- |
| **Core** (Inno Setup *Minimal Core* component, `-Profile Core` / `--profile=core`) | `tomoyo`, `tomoyo-webview-host` (6 Svelte 5 UIs), `tomoyo-cli`, OS native UI font stack (font-free bundle), sharded `registry/` | Pure ultra-low-memory app/file launcher; install any plugins on demand from Plugin Center |
| **Suite** (GitHub Release downloads: `*-windows-x64-setup.exe`, `*-portable.zip`, `*-linux-x86_64.tar.gz`, `*-linux-arm64.tar.gz`) | Everything in Core + `tomoyo-capture` (screenshot, pin, scroll stitch, MP4/GIF recording, merge) + all 10 STDIO official plugins (`ocr`, `notes`, `md-editor`, `translate`, `capture`, `clipboard`, `winlayout`, `ai`, `projects`, `ssh`) + 2 zero-permission WASM official plugins (`devtools`, `regex`) + 4 reference examples | Complete out-of-the-box desktop productivity suite (all child helpers exit to 0 MB idle) |

## 2. Verifying Release Artifacts (SHA-256 + SLSA Provenance)

1. Verify file checksums against the unified `SHA256SUMS.txt` attached to every release:
   ```powershell
   Get-FileHash Tomoyo-v4.0.1-windows-x64-setup.exe -Algorithm SHA256
   ```
2. Verify GitHub Build Provenance (SLSA Level 3 via `actions/attest-build-provenance`):
   ```bash
   gh attestation verify Tomoyo-v4.0.1-windows-x64-setup.exe --owner q871958549
   gh attestation verify Tomoyo-v4.0.1-linux-x86_64.tar.gz --owner q871958549
   ```
3. Verify the 4 public Rust crates (`tomoyo-protocol`, `tomoyo-everything`, `tomoyo-sdk`, `tomoyo-wasm-sdk`) via `.github/workflows/publish-sdk.yml` (`dry_run: true` packaging & freeze-test gate before publishing).

## 3. Optional Windows Authenticode Signing Hook

`.github/workflows/release.yml` automatically signs all Windows release executables and the Inno Setup installer using `signtool.exe` (SHA-256 + RFC 3161 DigiCert timestamp) whenever the following repository secrets are configured:

- `WINDOWS_CERT_PFX_BASE64`: Base64-encoded PKCS#12 (`.pfx`) code-signing certificate (e.g., SignPath Foundation open-source certificate or EV cert).
- `WINDOWS_CERT_PASSWORD`: Passphrase protecting the `.pfx` file.

When those secrets are absent (e.g., community forks or local test tags), the signing step skips cleanly while keeping `SHA256SUMS.txt` and SLSA Build Provenance attestations active.
