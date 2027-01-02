#!/usr/bin/env node
// Release-readiness & anti-drift audit for Tomoyo Launcher v4.0.0+.
// Verifies SDK contracts, manifests, README/site/llms parity, image links, and dry-run manifest sync.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';

function fail(msg) {
  console.error(`[FAIL] ${msg}`);
  process.exit(1);
}

function assertExists(rel) {
  if (!fs.existsSync(rel)) fail(`Missing required release artifact/doc: ${rel}`);
}

function readText(rel) {
  assertExists(rel);
  return fs.readFileSync(rel, 'utf8');
}

function readJson(rel) {
  try {
    return JSON.parse(readText(rel));
  } catch (err) {
    fail(`Invalid JSON in ${rel}: ${err.message}`);
  }
}

function cjkRatio(text) {
  const cjk = (text.match(/[\u3400-\u9fff]/g) ?? []).length;
  const alpha = (text.match(/[A-Za-z]/g) ?? []).length;
  const total = cjk + alpha;
  return { cjk, alpha, ratio: total > 0 ? cjk / total : 0 };
}

function parseWorkspaceVersion() {
  const cargo = readText('Cargo.toml');
  const sec = cargo.match(/\[workspace\.package\]([\s\S]*?)(?:\n\[|$)/);
  const ver = sec?.[1].match(/^\s*version\s*=\s*"([^"]+)"/m)?.[1];
  if (!ver) fail('Could not parse [workspace.package].version from Cargo.toml');
  return ver;
}

const requiredFiles = [
  'docs/PROTOCOL_STABILITY.md',
  'docs/RELEASE_SIGNING.md',
  'docs/DISTRIBUTION.md',
  'docs/GOVERNANCE.md',
  'docs/WAYLAND_PORTAL_GLOBALSHORTCUTS.md',
  '.github/workflows/publish-sdk.yml',
  '.github/workflows/release.yml',
  '.github/workflows/pages.yml',
  'packaging/linux/PKGBUILD',
  'packaging/linux/tomoyo.service',
  'packaging/linux/aur-tomoyo-launcher/PKGBUILD',
  'packaging/linux/aur-tomoyo-launcher/.SRCINFO',
  'packaging/macos/build-app-bundle.sh',
  'packaging/homebrew/Casks/tomoyo.rb',
  'packaging/winget/TomoyoContributors.Tomoyo.yaml',
  'packaging/winget/TomoyoContributors.Tomoyo.installer.yaml',
  'packaging/winget/TomoyoContributors.Tomoyo.locale.en-US.yaml',
  'packaging/winget/TomoyoContributors.Tomoyo.locale.zh-CN.yaml',
  'scripts/install-local.sh',
  'scripts/gen-linux-tarball.sh',
];
requiredFiles.forEach(assertExists);

// Anti-drift 1: README language, disambiguation, cross-links & banned misinformation.
const readmeEn = readText('README.md');
const readmeZh = readText('README_ZH.md');
const enStats = cjkRatio(readmeEn);
const zhStats = cjkRatio(readmeZh);
if (enStats.ratio >= 0.05 || enStats.alpha < 500) {
  fail(`README.md must be predominantly English (cjk=${enStats.cjk}, alpha=${enStats.alpha}, ratio=${enStats.ratio.toFixed(3)})`);
}
if (zhStats.cjk < 150 || zhStats.ratio < 0.15) {
  fail(`README_ZH.md must be predominantly Chinese (cjk=${zhStats.cjk}, alpha=${zhStats.alpha}, ratio=${zhStats.ratio.toFixed(3)})`);
}
if (!readmeEn.includes('README_ZH.md') || !readmeZh.includes('README.md')) {
  fail('README.md and README_ZH.md must cross-link each other');
}
const bannedMisinfoRe = [/rust\s+d2d/i, /d2d\s*绘制/i, /\b1\.2\s*mb\b/i];
for (const [name, body] of [['README.md', readmeEn], ['README_ZH.md', readmeZh]]) {
  if (!body.includes('Tomoyo Launcher') || !body.includes('TOMOYO Linux')) {
    fail(`${name} must include both "Tomoyo Launcher" and "TOMOYO Linux" disambiguation`);
  }
  for (const re of bannedMisinfoRe) {
    if (re.test(body)) fail(`${name} contains prohibited stale claim matching ${re}`);
  }
}

// Anti-drift 2: Version sync with Cargo.toml and zero stale Protocol v2 claims.
const wsVersion = parseWorkspaceVersion();
const versionDocs = ['site/index.html', 'llms.txt', 'llms-full.txt'];
for (const rel of versionDocs) {
  const body = readText(rel);
  if (!body.includes(wsVersion)) {
    fail(`${rel} version drift: expected workspace version ${wsVersion}`);
  }
}
const protocolDocs = [
  'README.md',
  'README_ZH.md',
  'site/index.html',
  'site/docs/comparison.html',
  'site/docs/comparison.md',
  'site/docs/benchmarks.html',
  'site/docs/benchmarks.md',
  'llms.txt',
  'llms-full.txt',
];
for (const rel of protocolDocs) {
  if (/protocol\s*v2\b/i.test(readText(rel))) {
    fail(`${rel} contains stale "Protocol v2" claim (expected Protocol v3)`);
  }
}

// Anti-drift 3: publish-sdk.yml must list all 4 public crates.
const pubSdkYml = readText('.github/workflows/publish-sdk.yml');
const publicCrates = ['tomoyo-protocol', 'tomoyo-everything', 'tomoyo-sdk', 'tomoyo-wasm-sdk'];
for (const crate of publicCrates) {
  if (!pubSdkYml.includes(crate)) {
    fail(`.github/workflows/publish-sdk.yml is missing public crate: ${crate}`);
  }
}

// Anti-drift 4: referenced assets exist & pages.yml copies screenshots when referenced.
const siteIndex = readText('site/index.html');
for (const body of [readmeEn, readmeZh, siteIndex]) {
  for (const m of body.matchAll(/(?:src|href)="(assets\/[^"]+)"/g)) {
    assertExists(m[1]);
  }
}
const pagesYml = readText('.github/workflows/pages.yml');
if (siteIndex.includes('assets/screenshots/') && !pagesYml.includes('assets/screenshots/')) {
  fail('.github/workflows/pages.yml must copy assets/screenshots/ into _site/assets/screenshots/');
}

const scoop = readJson('packaging/scoop/tomoyo.json');
if (!scoop.architecture?.['64bit']?.url || !scoop.architecture?.arm64?.url) {
  fail('packaging/scoop/tomoyo.json must define both 64bit and arm64 architectures');
}

const regIndex = readJson('registry/index.json');
if (!Array.isArray(regIndex.shards) || regIndex.shards.length === 0) {
  fail('registry/index.json must declare non-empty shards array');
}
let totalShardPlugins = 0;
for (const entry of regIndex.shards) {
  const shardJson = readJson(entry.source);
  totalShardPlugins += Array.isArray(shardJson.plugins) ? shardJson.plugins.length : 0;
}
if (totalShardPlugins < 16 || (regIndex.total_count ?? 0) !== totalShardPlugins) {
  fail(`registry shard count mismatch (total_count=${regIndex.total_count}, shards=${totalShardPlugins})`);
}

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'tomoyo-rel-audit-'));
try {
  execFileSync(
    process.execPath,
    [
      'scripts/sync-release-manifests.mjs',
      '--version',
      wsVersion,
      '--setup-sha256',
      'a'.repeat(64),
      '--zip-sha256',
      'b'.repeat(64),
      '--arm64-zip-sha256',
      'c'.repeat(64),
      '--src-sha256',
      'd'.repeat(64),
      '--out-dir',
      tmpDir,
    ],
    { stdio: 'pipe' },
  );

  const expectedOut = [
    'tomoyo.scoop.json',
    'TomoyoContributors.Tomoyo.yaml',
    'TomoyoContributors.Tomoyo.installer.yaml',
    'TomoyoContributors.Tomoyo.locale.en-US.yaml',
    'TomoyoContributors.Tomoyo.locale.zh-CN.yaml',
    'PKGBUILD',
    'PKGBUILD.aur',
    '.SRCINFO.aur',
  ];
  for (const name of expectedOut) {
    const p = path.join(tmpDir, name);
    assertExists(p);
    if (!fs.readFileSync(p, 'utf8').includes(wsVersion)) {
      fail(`Synced manifest ${name} did not update version to ${wsVersion}`);
    }
  }
  const syncedScoop = JSON.parse(fs.readFileSync(path.join(tmpDir, 'tomoyo.scoop.json'), 'utf8'));
  if (
    syncedScoop.architecture['64bit'].hash !== 'b'.repeat(64) ||
    syncedScoop.architecture.arm64.hash !== 'c'.repeat(64)
  ) {
    fail('Synced scoop manifest did not assign distinct 64bit and arm64 SHA-256 hashes');
  }
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}

const installSh = readText('scripts/install-local.sh');
if (!installSh.includes('"$REPO_ROOT/tomoyo"') || !installSh.includes('"$REPO_ROOT/VERSION"') || !installSh.includes('tomoyo-icon-transparent.png')) {
  fail('scripts/install-local.sh must support unpacked root binaries, VERSION file, and transparent icon fallback');
}
const pkgLinuxSh = readText('scripts/gen-linux-tarball.sh');
const relYml = readText('.github/workflows/release.yml');
if (!pkgLinuxSh.includes('tomoyo-icon-transparent.png') || !pkgLinuxSh.includes('$STAGE/VERSION') || !pkgLinuxSh.includes('install-local.sh')) {
  fail('scripts/gen-linux-tarball.sh must stage transparent icon, VERSION, and test unpacked install-local.sh');
}
if (!relYml.includes('gen-linux-tarball.sh "$tag" "x86_64" "$tgz" --verify') || !relYml.includes('gen-linux-tarball.sh "$tag" "arm64" "$tgz" --verify')) {
  fail('.github/workflows/release.yml must package & verify both x86_64 and arm64 tarballs via gen-linux-tarball.sh');
}
assertExists('scripts/package-linux-deb.sh');
if (fs.readFileSync('scripts/package-linux-deb.sh').includes(0x0D)) {
  fail('scripts/package-linux-deb.sh must use LF line endings');
}
if (!relYml.includes('package-linux-deb.sh "$tag" "amd64" "$deb" --verify') || !relYml.includes('package-linux-deb.sh "$tag" "arm64" "$deb" --verify')) {
  fail('.github/workflows/release.yml must package & verify both amd64 and arm64 .deb archives');
}
const scriptTemplatesDir = 'templates/script-commands';
const scriptTplFiles = fs.existsSync(scriptTemplatesDir)
  ? fs.readdirSync(scriptTemplatesDir).filter((f) => /\.(sh|py|ps1)$/i.test(f))
  : [];
if (scriptTplFiles.length < 8) {
  fail(`Expected at least 8 curated scripts in ${scriptTemplatesDir}, found ${scriptTplFiles.length}`);
}
execFileSync(process.execPath, ['scripts/sync-package-manifests.mjs', '--check'], { stdio: 'pipe' });
const [wsMaj = '4', wsMin = '2'] = wsVersion.split('.');
const nextMinorVer = `${wsMaj}.${Number(wsMin) + 1}.0`;
execFileSync(process.execPath, ['scripts/prepare-release.mjs', '--version', nextMinorVer, '--dry-run'], { stdio: 'pipe' });

console.log(`[OK] Release readiness & anti-drift verified (v${wsVersion}, ${requiredFiles.length} docs/manifests, ${publicCrates.length} public crates, ${totalShardPlugins} registry plugins across ${regIndex.shards.length} shards, ${scriptTplFiles.length} script presets, dry-run sync & v${nextMinorVer} prep).`);
