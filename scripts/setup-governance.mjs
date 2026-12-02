#!/usr/bin/env node
// Activates versioned Git anti-bloat hooks (.githooks), deterministic LF/CRLF policy,
// working-tree EOL sync (--fix-eol), and optional weekly systemd --user workspace GC timer.
// Usage: node scripts/setup-governance.mjs [--fix-eol] [--install-timer]

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync, spawnSync } from "node:child_process";

const repoRoot = path.resolve(".");
const fixEol = process.argv.includes("--fix-eol");
const installTimer = process.argv.includes("--install-timer");

for (const hook of [".githooks/pre-commit", ".githooks/pre-push"]) {
  if (!fs.existsSync(hook)) {
    console.error(`[FAIL] Missing hook script: ${hook}`);
    process.exit(1);
  }
  if (process.platform !== "win32") {
    fs.chmodSync(hook, 0o755);
  }
}

execFileSync("git", ["config", "core.hooksPath", ".githooks"], { stdio: "inherit" });
execFileSync("git", ["config", "core.autocrlf", "false"], { stdio: "inherit" });
const configured = execFileSync("git", ["config", "--get", "core.hooksPath"], { encoding: "utf8" }).trim();
console.log(`[OK] Git hooks & LF policy enabled: core.hooksPath=${configured}, core.autocrlf=false`);

function scanEolState() {
  const eolOut = execFileSync("git", ["ls-files", "--eol"], { encoding: "utf8" });
  const indexDrift = [];
  const lfWorktreeDrift = [];
  const crlfWorktreeDrift = [];
  for (const raw of eolOut.split(/\r?\n/)) {
    if (!raw.includes("\t")) continue;
    const [meta, file] = raw.split("\t");
    if (!file) continue;
    if (meta.includes("attr/text eol=lf")) {
      if (/\bi\/(?:crlf|mixed)\b/.test(meta)) indexDrift.push(file);
      if (/\bw\/(?:crlf|mixed)\b/.test(meta)) lfWorktreeDrift.push(file);
    } else if (meta.includes("attr/text eol=crlf")) {
      if (/\bi\/(?:crlf|mixed)\b/.test(meta)) indexDrift.push(file);
      if (/\bw\/(?:lf|mixed)\b/.test(meta)) crlfWorktreeDrift.push(file);
    }
  }
  return {
    indexDrift,
    lfWorktreeDrift,
    crlfWorktreeDrift,
    allDrift: [...new Set([...indexDrift, ...lfWorktreeDrift, ...crlfWorktreeDrift])],
  };
}

function rewriteFileEol(file, targetEol) {
  if (!fs.existsSync(file)) return false;
  const buf = fs.readFileSync(file);
  if (buf.includes(0)) return false;
  const src = buf.toString("utf8");
  const normalized = targetEol === "crlf"
    ? src.replace(/\r\n?/g, "\n").replace(/\n/g, "\r\n")
    : src.replace(/\r\n?/g, "\n");
  if (normalized === src) return false;
  fs.writeFileSync(file, normalized, "utf8");
  return true;
}

let state = scanEolState();
if (fixEol && state.allDrift.length > 0) {
  if (state.indexDrift.length > 0) {
    for (let i = 0; i < state.indexDrift.length; i += 50) {
      execFileSync("git", ["add", "--renormalize", "--", ...state.indexDrift.slice(i, i + 50)], { stdio: "inherit" });
    }
  }
  let rewritten = 0;
  for (const file of state.lfWorktreeDrift) {
    if (rewriteFileEol(file, "lf")) rewritten++;
  }
  for (const file of state.crlfWorktreeDrift) {
    if (rewriteFileEol(file, "crlf")) rewritten++;
  }
  if (rewritten > 0) {
    spawnSync("git", ["update-index", "--really-refresh", "-q"], { stdio: "ignore" });
    console.log(`[OK] Normalized working-tree EOLs on ${rewritten} file(s) to match .gitattributes.`);
  }
  state = scanEolState();
}

if (state.allDrift.length > 0) {
  console.warn(`[WARN] ${state.allDrift.length} file(s) need .gitattributes EOL alignment (run \`node scripts/setup-governance.mjs --fix-eol\`):`);
  for (const f of state.allDrift.slice(0, 20)) console.warn(`  - ${f}`);
  if (state.allDrift.length > 20) console.warn(`  ... and ${state.allDrift.length - 20} more`);
} else {
  console.log("[OK] Zero CRLF/mixed EOL drift detected on governed files.");
}

if (fs.existsSync("frontend/package-lock.json")) {
  const installedLock = "frontend/node_modules/.package-lock.json";
  const stale = !fs.existsSync(installedLock)
    || fs.statSync("frontend/package-lock.json").mtimeMs > fs.statSync(installedLock).mtimeMs;
  if (stale) {
    console.warn("[WARN] frontend/node_modules is missing or older than package-lock.json — run `cd frontend && npm ci`.");
  } else {
    console.log("[OK] frontend/node_modules is in sync with frontend/package-lock.json.");
  }
}

if (installTimer) {
  if (process.platform !== "linux") {
    console.log("[INFO] --install-timer is Linux systemd --user specific; run `node scripts/workspace-gc.mjs --apply` via Task Scheduler or manually on this OS.");
    process.exit(0);
  }
  const hasSystemctl = spawnSync("systemctl", ["--user", "status"], { stdio: "ignore" }).status !== null;
  if (!hasSystemctl) {
    console.warn("[WARN] systemd --user not available in this environment; skipping timer installation.");
    process.exit(0);
  }

  const unitDir = path.join(os.homedir(), ".config", "systemd", "user");
  fs.mkdirSync(unitDir, { recursive: true });
  const nodeBin = process.execPath;
  const gcScript = path.join(repoRoot, "scripts", "workspace-gc.mjs");

  const serviceUnit = `[Unit]
Description=Tomoyo Workspace Anti-Bloat Incremental Cache GC

[Service]
Type=oneshot
WorkingDirectory=${repoRoot}
Nice=19
IOSchedulingClass=idle
ExecStart=${nodeBin} ${gcScript} --apply --max-age-days=7
`;
  const timerUnit = `[Unit]
Description=Weekly Tomoyo Workspace Disk GC

[Timer]
OnCalendar=weekly
Persistent=true
RandomizedDelaySec=1h

[Install]
WantedBy=timers.target
`;

  fs.writeFileSync(path.join(unitDir, "tomoyo-workspace-gc.service"), serviceUnit, "utf8");
  fs.writeFileSync(path.join(unitDir, "tomoyo-workspace-gc.timer"), timerUnit, "utf8");

  execFileSync("systemctl", ["--user", "daemon-reload"], { stdio: "inherit" });
  execFileSync("systemctl", ["--user", "enable", "--now", "tomoyo-workspace-gc.timer"], { stdio: "inherit" });
  const active = execFileSync("systemctl", ["--user", "is-active", "tomoyo-workspace-gc.timer"], {
    encoding: "utf8",
  }).trim();
  console.log(`[OK] Installed & enabled tomoyo-workspace-gc.timer (state=${active})`);
}
