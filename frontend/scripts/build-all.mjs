// Builds ephemeral WebView single-file HTML bundles (core Settings + Hybrid official plugin UIs).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { packInlineScript } from './deflate_inline.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const repoRoot = path.resolve(root, '..');
const distDir = path.join(root, 'dist');
fs.rmSync(distDir, { recursive: true, force: true });
fs.mkdirSync(distDir, { recursive: true });

const ALPHABET = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ';
const shortCssVarName = (idx) =>
  idx < ALPHABET.length
    ? `--${ALPHABET[idx]}`
    : `--${ALPHABET[Math.floor(idx / ALPHABET.length) - 1]}${ALPHABET[idx % ALPHABET.length]}`;

const DYN_PREFIXES = ['theme-', 'is-', 't-btn-', 't-input-', 't-select-', 'btn-rescue-', 'wb-'];
const PROTECTED_CLASS_PREFIXES = ['theme-', 'is-', 't-btn-', 't-input-', 't-select-', 'btn-rescue-', 'wb-'];
const PROTECTED_CLASSES = new Set([
  'lucide', 'window-frame', 'scroll', 'subbar', 'store-import-btn', 's-inp', 'cfg-pill', 'hk-pill',
  'mono', 'mark', 'brand-logo', 'titlebar', 'hit-pop', 'hit-item', 'nav-item', 'nav-badge',
  'upd-pill', 'toast', 'conflict-bar-btn', 'mchip', 'src-card', 'det-head', 'adv-details',
  'adv-sum', 'v2-row', 'mod-card', 'store-toolbar', 'web-bar', 'hero-acts', 'log-toolbar',
  'creator', 'mcp-form', 'sidebar', 'main', 'shell', 't-hk-box', 't-seg-btn', 't-input-wrap',
]);

function splitTopCssRules(css) {
  const rules = [];
  let depth = 0, start = 0, inStr = '';
  for (let i = 0; i < css.length; i++) {
    const ch = css[i];
    if (inStr) {
      if (ch === '\\') i++;
      else if (ch === inStr) inStr = '';
      continue;
    }
    if (ch === '"' || ch === "'") inStr = ch;
    else if (ch === '{') depth++;
    else if (ch === '}') {
      depth--;
      if (depth === 0) {
        rules.push(css.slice(start, i + 1));
        start = i + 1;
      }
    }
  }
  if (start < css.length) rules.push(css.slice(start));
  return rules;
}

// Prunes unused CSS selectors, shortens internal-only CSS custom properties, and renames
// provably static-only internal CSS classes inside self-contained single-file HTML bundles.
function optimizeSingleFileCss(html) {
  const sOpen = html.search(/<style\b[^>]*>/i);
  const sClose = html.indexOf('</style>', sOpen);
  if (sOpen < 0 || sClose <= sOpen) return html;
  const sBodyStart = html.indexOf('>', sOpen) + 1;
  let css = html.slice(sBodyStart, sClose);
  let outside = html.slice(0, sBodyStart) + html.slice(sClose);

  const usedTokens = new Set(outside.match(/[a-zA-Z_-][a-zA-Z0-9_-]*/g) || []);
  const isClassUsed = (cls) =>
    usedTokens.has(cls) ||
    cls === 'lucide' ||
    cls === 'window-frame' ||
    DYN_PREFIXES.some((p) => cls.startsWith(p));

  const keptRules = [];
  const usedKeyframes = new Set();
  for (const rule of splitTopCssRules(css)) {
    const trimmed = rule.trim();
    if (!trimmed) continue;
    if (trimmed.startsWith('@')) {
      keptRules.push(trimmed);
      continue;
    }
    const braceIdx = trimmed.indexOf('{');
    if (braceIdx < 0) continue;
    const selPart = trimmed.slice(0, braceIdx);
    const bodyPart = trimmed.slice(braceIdx);
    const sels = selPart.split(',').map((s) => s.trim()).filter((sel) => {
      if (!sel) return false;
      const classes = [...sel.matchAll(/\.([a-zA-Z_-][a-zA-Z0-9_-]*)/g)].map((m) => m[1]);
      return classes.every(isClassUsed);
    });
    if (sels.length > 0) {
      const rebuilt = `${sels.join(',')}${bodyPart}`;
      keptRules.push(rebuilt);
      for (const km of bodyPart.matchAll(/animation(?:-name)?:([^;}]+)/g)) {
        for (const tok of km[1].match(/[a-zA-Z_-][a-zA-Z0-9_-]*/g) || []) usedKeyframes.add(tok);
      }
    }
  }
  css = keptRules
    .filter((r) => {
      const km = r.match(/^@keyframes\s+([a-zA-Z_-][a-zA-Z0-9_-]*)/);
      return !km || usedKeyframes.has(km[1]);
    })
    .join('');

  const externalVars = new Set(outside.match(/--[a-zA-Z_][a-zA-Z0-9_-]*/g) || []);
  const counts = new Map();
  for (const m of css.matchAll(/--[a-zA-Z_][a-zA-Z0-9_-]*/g)) {
    const name = m[0];
    if (!externalVars.has(name) && name.length > 3) counts.set(name, (counts.get(name) || 0) + 1);
  }
  const ranked = [...counts.entries()].sort((a, b) => (b[0].length - 3) * b[1] - (a[0].length - 3) * a[1]);
  const mapping = new Map();
  let slot = 0;
  for (const [name] of ranked) {
    let cand = shortCssVarName(slot++);
    while (externalVars.has(cand) || counts.has(cand)) cand = shortCssVarName(slot++);
    if (cand.length < name.length) mapping.set(name, cand);
  }
  if (mapping.size > 0) css = css.replace(/--[a-zA-Z_][a-zA-Z0-9_-]*/g, (tok) => mapping.get(tok) || tok);

  // Shorten static-only CSS classes (never referenced outside class="..." attributes).
  // Matches double-quoted literal class="a b" only (ignores dynamic template/ternary expressions).
  const staticClassRe = /\bclass="([a-zA-Z0-9_ -]+)"/g;
  const nonClassHtml = outside.replace(staticClassRe, '');
  const nonClassTokens = new Set(nonClassHtml.match(/[a-zA-Z_-][a-zA-Z0-9_-]*/g) || []);
  const clsCounts = new Map();
  for (const m of css.matchAll(/\.([a-zA-Z_-][a-zA-Z0-9_-]*)/g)) {
    const cls = m[1];
    if (cls.length < 4 || PROTECTED_CLASSES.has(cls) || PROTECTED_CLASS_PREFIXES.some((p) => cls.startsWith(p))) continue;
    if (nonClassTokens.has(cls)) continue;
    clsCounts.set(cls, (clsCounts.get(cls) || 0) + 1);
  }
  for (const m of outside.matchAll(staticClassRe)) {
    for (const tok of m[1].split(/\s+/)) {
      if (clsCounts.has(tok)) clsCounts.set(tok, clsCounts.get(tok) + 1);
    }
  }
  const taken = new Set([...usedTokens, ...(css.match(/[a-zA-Z_-][a-zA-Z0-9_-]*/g) || [])]);
  const clsMap = new Map();
  const shortClassName = (i) =>
    i < ALPHABET.length ? ALPHABET[i] : `${ALPHABET[Math.floor(i / ALPHABET.length) - 1]}${(i % ALPHABET.length).toString(36)}`;
  let cSlot = 0;
  for (const [cls, count] of [...clsCounts.entries()].sort((a, b) => (b[0].length - 1) * b[1] - (a[0].length - 1) * a[1])) {
    if (count < 2) continue;
    let cand = shortClassName(cSlot++);
    while (taken.has(cand)) cand = shortClassName(cSlot++);
    if (cand.length < cls.length) { clsMap.set(cls, cand); taken.add(cand); }
  }
  if (clsMap.size > 0) {
    css = css.replace(/\.([a-zA-Z_-][a-zA-Z0-9_-]*)(?![a-zA-Z0-9_-])/g, (full, name) => (clsMap.has(name) ? `.${clsMap.get(name)}` : full));
    outside = outside.replace(staticClassRe, (_, val) => {
      const next = val.split(/\s+/).map((tok) => clsMap.get(tok) || tok).join(' ');
      return `class="${next}"`;
    });
  }
  const sIns = outside.indexOf('</style>');
  if (sIns < 0) throw new Error('Lost </style> tag during CSS optimization');
  return outside.slice(0, sIns) + css + outside.slice(sIns);
}

const viteBin = path.join(root, 'node_modules', 'vite', 'bin', 'vite.js');
const targets = [
  { entry: 'settings', outFile: path.join(distDir, 'settings.html'), label: 'settings.html' },
  { entry: 'translator', outFile: path.join(repoRoot, 'plugins', 'official-translate', 'ui', 'index.html'), label: 'official-translate/ui/index.html' },
  { entry: 'clipboard', outFile: path.join(repoRoot, 'plugins', 'official-clipboard', 'ui', 'index.html'), label: 'official-clipboard/ui/index.html' },
  { entry: 'notes', outFile: path.join(repoRoot, 'plugins', 'official-notes', 'ui', 'index.html'), label: 'official-notes/ui/index.html' },
  { entry: 'ocr', outFile: path.join(repoRoot, 'plugins', 'builtin-ocr', 'ui', 'index.html'), label: 'builtin-ocr/ui/index.html' },
  { entry: 'merge', outFile: path.join(repoRoot, 'plugins', 'official-capture', 'ui', 'merge.html'), label: 'official-capture/ui/merge.html' },
];

for (const { entry, outFile } of targets) {
  execFileSync(process.execPath, [viteBin, 'build'], {
    cwd: root,
    stdio: 'inherit',
    env: { ...process.env, TOMOYO_ENTRY: entry },
  });
  const builtFile = path.join(distDir, `${entry}.html`);
  let html = optimizeSingleFileCss(fs.readFileSync(builtFile, 'utf8'));
  const openIdx = html.search(/<script\b[^>]*>/i);
  const closeIdx = html.lastIndexOf('</script>');
  if (openIdx >= 0 && closeIdx > openIdx) {
    const openEnd = html.indexOf('>', openIdx) + 1;
    const js = html.slice(openEnd, closeIdx).replace(/https:\/\/svelte\.dev\/e\/[a-z0-9_]+/g, 'svelte_err');
    const packedJs = packInlineScript(js);
    const withoutScript = (html.slice(0, openIdx) + html.slice(closeIdx + '</script>'.length)).replace(/\r\n?/g, '\n');
    if (withoutScript.includes('\r')) throw new Error(`Unexpected CR byte in HTML shell for ${entry}`);
    html = withoutScript.replace('</body>', () => `<script>${packedJs}</script>\n</body>`);
  } else {
    html = html.replace(/\r\n?/g, '\n');
  }
  fs.mkdirSync(path.dirname(outFile), { recursive: true });
  fs.writeFileSync(outFile, html, 'utf8');
  if (path.resolve(outFile) !== path.resolve(builtFile)) fs.rmSync(builtFile, { force: true });
}

const summary = targets.map(({ outFile, label }) => `${label} (${(fs.statSync(outFile).size / 1024).toFixed(1)} KB)`);
console.log(`[OK] Built ${targets.length} single-file WebView bundles: ${summary.join(' · ')}`);
