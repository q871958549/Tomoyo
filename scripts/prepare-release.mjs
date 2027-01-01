#!/usr/bin/env node
// Atomic version bump helper for preparing a new Tomoyo release (e.g., v4.2.0).
// Never commits, never creates Git tags, and never publishes releases.
//
// Usage:
//   node scripts/prepare-release.mjs --version 4.2.0 --dry-run
//   node scripts/prepare-release.mjs --version 4.2.0

import fs from 'node:fs';
import path from 'node:path';

const args = process.argv.slice(2);
const dryRun = args.includes('--dry-run');
const vIdx = args.indexOf('--version');
const rawVer = vIdx >= 0 && vIdx + 1 < args.length ? args[vIdx + 1] : '';
const nextVer = rawVer.replace(/^v/i, '').trim();

if (!/^\d+\.\d+\.\d+$/.test(nextVer)) {
  console.error(`Usage: node scripts/prepare-release.mjs --version X.Y.Z [--dry-run] (got '${rawVer}')`);
  process.exit(1);
}

const repoRoot = process.cwd();
const cargoPath = path.join(repoRoot, 'Cargo.toml');
const cargoRaw = fs.readFileSync(cargoPath, 'utf8');
const curVer = cargoRaw.match(/\[workspace\.package\][\s\S]*?^\s*version\s*=\s*"([^"]+)"/m)?.[1];
if (!curVer) {
  console.error('[FAIL] Could not locate [workspace.package] version in Cargo.toml');
  process.exit(1);
}

function escapeRe(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

const updates = [];
function stageFile(relPath, transform) {
  const full = path.join(repoRoot, relPath);
  if (!fs.existsSync(full)) return;
  const before = fs.readFileSync(full, 'utf8');
  const after = transform(before);
  if (after !== before) {
    updates.push({ relPath, full, after, changed: true });
  } else {
    updates.push({ relPath, full, after, changed: false });
  }
}

const curRe = new RegExp(`(?<=["'v])${escapeRe(curVer)}(?=["'\\s<>/,;)]|$)`, 'g');
const curCargoDepRe = new RegExp(
  `(tomoyo-(?:protocol|everything|core|providers|plugin-host|sdk)\\s*=\\s*\\{[^}]*version\\s*=\\s*")${escapeRe(curVer)}(")`,
  'g',
);

stageFile('Cargo.toml', (raw) =>
  raw
    .replace(
      /(\[workspace\.package\][\s\S]*?^\s*version\s*=\s*")[^"]+(")/m,
      `$1${nextVer}$2`,
    )
    .replace(curCargoDepRe, `$1${nextVer}$2`),
);

stageFile('frontend/package.json', (raw) => {
  const pkg = JSON.parse(raw);
  pkg.version = nextVer;
  return `${JSON.stringify(pkg, null, 2)}\n`;
});

for (const docRel of ['site/index.html', 'llms.txt', 'llms-full.txt']) {
  stageFile(docRel, (raw) => raw.replace(curRe, nextVer));
}

const changedFiles = updates.filter((u) => u.changed);
if (!dryRun) {
  for (const item of changedFiles) {
    fs.writeFileSync(item.full, item.after, 'utf8');
  }
}

const mode = dryRun ? 'DRY-RUN' : 'APPLIED';
console.log(
  `[${mode}] prepare-release v${curVer} -> v${nextVer}: ${changedFiles.length}/${updates.length} file(s) would update: ${changedFiles.map((u) => u.relPath).join(', ') || '(none)'}`,
);
if (!dryRun) {
  console.log('Next manual steps after user confirmation:');
  console.log(`  1. Review docs/RELEASE_NOTES_NEXT.md and git diff`);
  console.log(`  2. Wait for release build SHA256SUMS.txt, then run scripts/sync-package-manifests.mjs --version ${nextVer} --sha256sums <SHA256SUMS.txt>`);
  console.log(`  3. Only with explicit user approval: git tag -a v${nextVer} -m "Tomoyo v${nextVer}" && git push origin v${nextVer}`);
}
