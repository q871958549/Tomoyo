#!/usr/bin/env node
// Unified Package-Manager Manifest Synchronizer & Drift Verifier (zero extra npm deps).
// Updates or validates (--check):
//   1) packaging/linux/aur-tomoyo-launcher-bin/PKGBUILD & .SRCINFO (x86_64 + aarch64)
//   2) packaging/scoop/tomoyo.json (64bit + arm64)
//   3) packaging/winget/TomoyoContributors.Tomoyo*.yaml (schema 1.28.0, CRLF)
//   4) flake.nix (x86_64-linux + aarch64-linux)
//   5) packaging/homebrew/Casks/tomoyo.rb (macOS ARM64 DMG)
//
// Usage:
//   node scripts/sync-package-manifests.mjs --version <ver> --sha256sums <SHA256SUMS.txt> [--release-date YYYY-MM-DD] [--out-dir <dir>] [--check]
//   node scripts/sync-package-manifests.mjs --check

import fs from 'node:fs';
import path from 'node:path';

const args = process.argv.slice(2);
const checkOnly = args.includes('--check');
const bumpVersionOnly = args.includes('--bump-version-only');
function argVal(flag, fallback = '') {
  const i = args.indexOf(flag);
  return i >= 0 && i + 1 < args.length ? args[i + 1] : fallback;
}
if (args.includes('-h') || args.includes('--help')) {
  console.log('Usage: node scripts/sync-package-manifests.mjs [--version X.Y.Z] [--sha256sums FILE] [--release-date YYYY-MM-DD] [--out-dir DIR] [--check]');
  process.exit(0);
}

function fail(msg) {
  console.error(`[FAIL] ${msg}`);
  process.exit(1);
}

const repoRoot = path.resolve(argVal('--root', process.cwd()));
const outDir = argVal('--out-dir') ? path.resolve(argVal('--out-dir')) : '';
const cargoPath = path.join(repoRoot, 'Cargo.toml');
const wsVersion = fs.existsSync(cargoPath)
  ? fs.readFileSync(cargoPath, 'utf8').match(/\[workspace\.package\][\s\S]*?^\s*version\s*=\s*"([^"]+)"/m)?.[1] ?? ''
  : '';

const version = (argVal('--version') || wsVersion).replace(/^v/i, '');
if (!version || !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
  fail(`Invalid or missing --version '${version}' (expected X.Y.Z)`);
}

const shaFile = argVal('--sha256sums');
if (!checkOnly && !bumpVersionOnly && !shaFile) {
  fail('Missing --sha256sums <file> (required when writing manifests; pass --check for dry-run audit or --bump-version-only to align version before release checksums exist)');
}

const hex64 = /^[0-9a-f]{64}$/i;
function parseSha256Sums(filePath, ver) {
  if (!fs.existsSync(filePath)) fail(`SHA256SUMS file not found: ${filePath}`);
  const byName = new Map();
  for (const raw of fs.readFileSync(filePath, 'utf8').split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const m = line.match(/^([0-9a-fA-F]{64})\s+\*?(.+)$/);
    if (!m) fail(`Malformed SHA256SUMS line in ${filePath}: ${line}`);
    byName.set(path.basename(m[2].trim()), m[1].toLowerCase());
  }
  const need = (suffix) => {
    const name = `Tomoyo-v${ver}-${suffix}`;
    const h = byName.get(name);
    if (!h) fail(`Missing checksum entry for '${name}' in ${filePath}`);
    return h;
  };
  return {
    linuxX64: need('linux-x86_64.tar.gz'),
    linuxArm64: need('linux-arm64.tar.gz'),
    winX64Zip: need('windows-x64-portable.zip'),
    winArm64Zip: need('windows-arm64-portable.zip'),
    winSetup: need('windows-x64-setup.exe').toUpperCase(),
    macosArm64Dmg: byName.get(`Tomoyo-v${ver}-macos-arm64.dmg`) || need('macos-arm64.dmg'),
  };
}

const paths = {
  aurPkg: 'packaging/linux/aur-tomoyo-launcher-bin/PKGBUILD',
  aurSrc: 'packaging/linux/aur-tomoyo-launcher-bin/.SRCINFO',
  scoop: 'packaging/scoop/tomoyo.json',
  flake: 'flake.nix',
  wingetVer: 'packaging/winget/TomoyoContributors.Tomoyo.yaml',
  wingetInst: 'packaging/winget/TomoyoContributors.Tomoyo.installer.yaml',
  wingetEn: 'packaging/winget/TomoyoContributors.Tomoyo.locale.en-US.yaml',
  wingetZh: 'packaging/winget/TomoyoContributors.Tomoyo.locale.zh-CN.yaml',
  homebrewCask: 'packaging/homebrew/Casks/tomoyo.rb',
};
for (const rel of Object.values(paths)) {
  if (!fs.existsSync(path.join(repoRoot, rel))) fail(`Missing required packaging manifest: ${rel}`);
}

const readRel = (rel) => fs.readFileSync(path.join(repoRoot, rel), 'utf8');
const existingInst = readRel(paths.wingetInst);
const existingDate = existingInst.match(/^ReleaseDate:\s*(\d{4}-\d{2}-\d{2})\r?$/m)?.[1];
const releaseDate = argVal('--release-date') || (checkOnly && !shaFile && existingDate) || new Date().toISOString().slice(0, 10);

function extractCurrentHashes() {
  const pkg = readRel(paths.aurPkg);
  const scoop = JSON.parse(readRel(paths.scoop));
  const cask = readRel(paths.homebrewCask);
  const hashes = {
    linuxX64: pkg.match(/^sha256sums_x86_64=\('([^']+)'\)/m)?.[1] ?? '',
    linuxArm64: pkg.match(/^sha256sums_aarch64=\('([^']+)'\)/m)?.[1] ?? '',
    winX64Zip: scoop.architecture?.['64bit']?.hash ?? '',
    winArm64Zip: scoop.architecture?.arm64?.hash ?? '',
    winSetup: existingInst.match(/^\s*InstallerSha256:\s*(\S+)\r?$/m)?.[1] ?? '',
    macosArm64Dmg: cask.match(/^\s*sha256\s+"([0-9a-fA-F]{64})"/m)?.[1] ?? '',
  };
  for (const [k, v] of Object.entries(hashes)) {
    if (!hex64.test(v)) fail(`Invalid 64-char SHA-256 hash for ${k} in existing manifests: '${v}'`);
  }
  return {
    linuxX64: hashes.linuxX64.toLowerCase(),
    linuxArm64: hashes.linuxArm64.toLowerCase(),
    winX64Zip: hashes.winX64Zip.toLowerCase(),
    winArm64Zip: hashes.winArm64Zip.toLowerCase(),
    winSetup: hashes.winSetup.toUpperCase(),
    macosArm64Dmg: hashes.macosArm64Dmg.toLowerCase(),
  };
}

const hashes = shaFile ? parseSha256Sums(shaFile, version) : extractCurrentHashes();
const lf = (s) => s.replace(/\r\n/g, '\n');
const crlf = (s) => lf(s).replace(/\n/g, '\r\n');
const rewriteDlUrl = (u) =>
  u.replace(/\/releases\/download\/v[^/]+\/Tomoyo-v[^/]+?-(windows|linux)-/g, `/releases/download/v${version}/Tomoyo-v${version}-$1-`);

// 1. AUR -bin PKGBUILD & .SRCINFO
const nextAurPkg = lf(readRel(paths.aurPkg))
  .replace(/^pkgver=.+$/m, `pkgver=${version}`)
  .replace(/^pkgrel=.+$/m, 'pkgrel=1')
  .replace(/^sha256sums_x86_64=\('[^']+'\)$/m, `sha256sums_x86_64=('${hashes.linuxX64}')`)
  .replace(/^sha256sums_aarch64=\('[^']+'\)$/m, `sha256sums_aarch64=('${hashes.linuxArm64}')`);

const urlRepo = 'https://github.com/q871958549/Tomoyo';
const nextAurSrc = lf(readRel(paths.aurSrc))
  .replace(/^(\tpkgver = ).+$/m, `$1${version}`)
  .replace(/^(\tpkgrel = ).+$/m, '$11')
  .replace(/^(\tsource_x86_64 = ).+$/m, `$1Tomoyo-v${version}-linux-x86_64.tar.gz::${urlRepo}/releases/download/v${version}/Tomoyo-v${version}-linux-x86_64.tar.gz`)
  .replace(/^(\tsha256sums_x86_64 = ).+$/m, `$1${hashes.linuxX64}`)
  .replace(/^(\tsource_aarch64 = ).+$/m, `$1Tomoyo-v${version}-linux-arm64.tar.gz::${urlRepo}/releases/download/v${version}/Tomoyo-v${version}-linux-arm64.tar.gz`)
  .replace(/^(\tsha256sums_aarch64 = ).+$/m, `$1${hashes.linuxArm64}`);

// 2. Scoop manifest (64bit + arm64)
const scoopObj = JSON.parse(readRel(paths.scoop));
if (!scoopObj.architecture?.['64bit'] || !scoopObj.architecture?.arm64) {
  fail('packaging/scoop/tomoyo.json must define both 64bit and arm64 architectures');
}
scoopObj.version = version;
scoopObj.architecture['64bit'].url = rewriteDlUrl(scoopObj.architecture['64bit'].url);
scoopObj.architecture['64bit'].hash = hashes.winX64Zip;
scoopObj.architecture.arm64.url = rewriteDlUrl(scoopObj.architecture.arm64.url);
scoopObj.architecture.arm64.hash = hashes.winArm64Zip;
if (scoopObj.autoupdate?.architecture?.['64bit']) {
  scoopObj.autoupdate.architecture['64bit'].url = `https://github.com/q871958549/Tomoyo/releases/download/v$version/Tomoyo-v$version-windows-x64-portable.zip`;
}
if (scoopObj.autoupdate?.architecture?.arm64) {
  scoopObj.autoupdate.architecture.arm64.url = `https://github.com/q871958549/Tomoyo/releases/download/v$version/Tomoyo-v$version-windows-arm64-portable.zip`;
}
const nextScoop = `${JSON.stringify(scoopObj, null, 2)}\n`;

// 3. Winget 1.28.0 manifests (CRLF)
function renderWinget(rel) {
  const raw = lf(readRel(rel));
  if (!raw.includes('ManifestVersion: 1.28.0') || !raw.includes('1.28.0.schema.json')) {
    fail(`${rel} must conform to Winget ManifestVersion 1.28.0 schema`);
  }
  const updated = raw
    .replace(/^PackageVersion:\s*.+$/gm, `PackageVersion: ${version}`)
    .replace(/^ReleaseDate:\s*.+$/gm, `ReleaseDate: ${releaseDate}`)
    .replace(/^(\s*-\s*DisplayName:\s*Tomoyo v).+$/gm, `$1${version}`)
    .replace(/\/releases\/download\/v[^/]+\/Tomoyo-v[^/]+?-windows-x64-setup\.exe/g, `/releases/download/v${version}/Tomoyo-v${version}-windows-x64-setup.exe`)
    .replace(/\/releases\/tag\/v[^\s]+/g, `/releases/tag/v${version}`)
    .replace(/\/blob\/v[^/]+\/LICENSE-MIT/g, `/blob/v${version}/LICENSE-MIT`)
    .replace(/^(\s*InstallerSha256:\s*).+$/gm, `$1${hashes.winSetup}`);
  return crlf(updated);
}

// 4. Nix Flake (x86_64-linux + aarch64-linux)
const nextFlake = lf(readRel(paths.flake))
  .replace(/^(\s*version\s*=\s*)"[^"]+";$/m, `$1"${version}";`)
  .replace(/^(\s*x86_64-linux\s*=\s*)"[0-9a-fA-F]{64}";$/m, `$1"${hashes.linuxX64}";`)
  .replace(/^(\s*aarch64-linux\s*=\s*)"[0-9a-fA-F]{64}";$/m, `$1"${hashes.linuxArm64}";`);

// 5. Homebrew Cask (macOS ARM64 DMG)
const nextCask = lf(readRel(paths.homebrewCask))
  .replace(/^(\s*version\s+)"[^"]+"$/m, `$1"${version}"`)
  .replace(/^(\s*sha256\s+)"[0-9a-fA-F]{64}"$/m, `$1"${hashes.macosArm64Dmg}"`);

const outputs = [
  [paths.aurPkg, nextAurPkg],
  [paths.aurSrc, nextAurSrc],
  [paths.scoop, nextScoop],
  [paths.wingetVer, renderWinget(paths.wingetVer)],
  [paths.wingetInst, renderWinget(paths.wingetInst)],
  [paths.wingetEn, renderWinget(paths.wingetEn)],
  [paths.wingetZh, renderWinget(paths.wingetZh)],
  [paths.flake, nextFlake],
  [paths.homebrewCask, nextCask],
];

if (checkOnly) {
  const drifted = [];
  for (const [rel, expected] of outputs) {
    const actual = readRel(rel);
    if (actual !== expected) drifted.push(rel);
  }
  if (drifted.length > 0) {
    fail(`Package manifests out of sync for v${version}: ${drifted.join(', ')}`);
  }
  console.log(`[OK] Verified ${outputs.length} package manifests in sync for v${version} (AUR -bin, Scoop, Winget 1.28.0, Nix Flake).`);
  process.exit(0);
}

for (const [rel, content] of outputs) {
  const dst = outDir ? path.join(outDir, rel) : path.join(repoRoot, rel);
  fs.mkdirSync(path.dirname(dst), { recursive: true });
  fs.writeFileSync(dst, content, 'utf8');
}
console.log(`[OK] Synced ${outputs.length} package manifests to v${version} (${outDir || 'in-place'}).`);
