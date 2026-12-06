#!/usr/bin/env node
// Cross-platform Tomoyo Daily Workflow Smoke Suite (P1).
// Verifies strict resource budget, doctor health, official plugins & flows CLI against release binaries.

import { execFileSync } from "node:child_process";
import fs from "node:fs";

const ext = process.platform === "win32" ? ".exe" : "";
const bin = (name) => `./target/release/${name}${ext}`;

const checks = [
  { name: "strict-budget self-test", cmd: bin("tomoyo"), args: ["--self-test", "--strict-budget"] },
  { name: "ecosystem doctor", cmd: bin("tomoyo-cli"), args: ["doctor"] },
  { name: "official-ai self-test", cmd: bin("tomoyo-plugin-ai"), args: ["--self-test"] },
  { name: "official-clipboard self-test", cmd: bin("tomoyo-plugin-clipboard"), args: ["--self-test"] },
  { name: "AI query `kb tomoyo`", cmd: bin("tomoyo-cli"), args: ["dev", "plugins/official-ai", "--query", "kb tomoyo", "--once"] },
  { name: "AI RPC `get_init`", cmd: bin("tomoyo-cli"), args: ["dev", "plugins/official-ai", "--call", "get_init", "--once"] },
  { name: "projects query", cmd: bin("tomoyo-cli"), args: ["dev", "plugins/official-projects", "--query", "", "--once"] },
  { name: "ssh hosts query", cmd: bin("tomoyo-cli"), args: ["dev", "plugins/official-ssh", "--query", "", "--once"] },
  { name: "flows list CLI", cmd: bin("tomoyo-cli"), args: ["flows", "list"] },
];

console.log("=== Tomoyo Daily Workflow Smoke Suite ===");
let failures = 0;
for (const c of checks) {
  if (!fs.existsSync(c.cmd)) {
    console.error(`  [FAIL] ${c.name}: missing release binary (${c.cmd})`);
    failures++;
    continue;
  }
  const t0 = Date.now();
  try {
    execFileSync(c.cmd, c.args, { stdio: "pipe", encoding: "utf8" });
    console.log(`  [PASS] ${c.name.padEnd(30)} (${Date.now() - t0} ms)`);
  } catch (err) {
    console.error(`  [FAIL] ${c.name}: exit ${err.status ?? 1}`);
    const stderr = (err.stderr || err.stdout || "").toString().trim();
    if (stderr) console.error(stderr.split(/\r?\n/).slice(-6).join("\n"));
    failures++;
  }
}

if (failures > 0) {
  console.error(`\n[FAILED] Daily smoke suite failed (${failures}/${checks.length}).`);
  process.exit(1);
}
console.log(`\n[PASS] All ${checks.length}/${checks.length} daily workflow smoke checks passed!`);
