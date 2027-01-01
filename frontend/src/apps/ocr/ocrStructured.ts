import type { OcrBox } from './ocrHelpers';

export type OcrContentKind = 'table' | 'formula' | 'error_code' | 'prose';
export type OcrSmartAction = 'md-table' | 'csv-table' | 'latex' | 'code-block' | 'ai-diag';

interface CellSpan { x0: number; x1: number; text: string }

const CJK_RE = /[\u3400-\u9fff\uf900-\ufaff]/;
const GFM_SEP_RE = /^\s*\|?(?:\s*:?-{2,}:?\s*\|)+\s*:?-{2,}:?\s*\|?\s*$/;
const MATH_SYM_RE = /[×÷±∓≤⩽≥⩾≠≈≡∞∑∏∫∂∇√∈∉⊂⊆∪∩∀∃⇒⇔]|[⁰¹²³⁴⁵⁶⁷⁸⁹ⁿ₀-₉]/;
const GREEK_RE = /[α-ωΓΔΘΛΞΠΣΦΨΩ]/;
const LATEX_CMD_RE = /\\(?:frac|sqrt|sum|prod|int|alpha|beta|gamma|delta|theta|lambda|mu|pi|sigma|omega|times|div|pm|le|ge|ne|approx|infty)\b/;

const GREEK_MAP: Record<string, string> = {
  α: '\\alpha', β: '\\beta', γ: '\\gamma', δ: '\\delta', ε: '\\epsilon', ζ: '\\zeta',
  η: '\\eta', θ: '\\theta', ι: '\\iota', κ: '\\kappa', λ: '\\lambda', μ: '\\mu',
  ν: '\\nu', ξ: '\\xi', ο: 'o', π: '\\pi', ρ: '\\rho', σ: '\\sigma', ς: '\\varsigma',
  τ: '\\tau', υ: '\\upsilon', φ: '\\phi', χ: '\\chi', ψ: '\\psi', ω: '\\omega',
  Γ: '\\Gamma', Δ: '\\Delta', Θ: '\\Theta', Λ: '\\Lambda', Ξ: '\\Xi',
  Π: '\\Pi', Σ: '\\Sigma', Φ: '\\Phi', Ψ: '\\Psi', Ω: '\\Omega',
};
const SUP_MAP: Record<string, string> = {
  '⁰': '0', '¹': '1', '²': '2', '³': '3', '⁴': '4', '⁵': '5', '⁶': '6', '⁷': '7', '⁸': '8', '⁹': '9', '⁺': '+', '⁻': '-', '⁼': '=', 'ⁿ': 'n',
};
const SUB_MAP: Record<string, string> = {
  '₀': '0', '₁': '1', '₂': '2', '₃': '3', '₄': '4', '₅': '5', '₆': '6', '₇': '7', '₈': '8', '₉': '9', '₊': '+', '₋': '-', '₌': '=',
};
const TOKEN_PAIRS: Array<[RegExp, string]> = [
  [/<=>/g, ' \\Leftrightarrow '], [/=>/g, ' \\Rightarrow '], [/->/g, ' \\to '],
  [/<=/g, ' \\le '], [/>=/g, ' \\ge '], [/!=/g, ' \\ne '], [/\+-/g, ' \\pm '],
  [/×/g, ' \\times '], [/÷/g, ' \\div '], [/±/g, ' \\pm '], [/∓/g, ' \\mp '],
  [/[≤⩽]/g, ' \\le '], [/[≥⩾]/g, ' \\ge '], [/≠/g, ' \\ne '], [/≈/g, ' \\approx '],
  [/≡/g, ' \\equiv '], [/∞/g, '\\infty'], [/∑/g, '\\sum'], [/∏/g, '\\prod'],
  [/∫/g, '\\int'], [/∂/g, '\\partial'], [/∇/g, '\\nabla'], [/∈/g, ' \\in '],
  [/∉/g, ' \\notin '], [/⊆/g, ' \\subseteq '], [/⊂/g, ' \\subset '],
  [/∪/g, ' \\cup '], [/∩/g, ' \\cap '], [/∀/g, '\\forall '], [/∃/g, '\\exists '],
  [/→/g, ' \\to '], [/⇒/g, ' \\Rightarrow '], [/⇔/g, ' \\Leftrightarrow '],
  [/·/g, ' \\cdot '], [/°/g, '^{\\circ}'],
];

function joinAdj(a: string, b: string): string {
  const l = a.trimEnd(), r = b.trimStart();
  if (!l || !r) return l || r;
  return CJK_RE.test(l.slice(-1)) && CJK_RE.test(r[0]!) ? `${l}${r}` : `${l} ${r}`;
}

function reconstructSpatialRows(text: string, boxes?: readonly OcrBox[]): string[][] | null {
  const valid = (boxes ?? []).filter((b) => b && b.text?.trim().length > 0);
  if (valid.length < 3) return null;
  const trimmed = text.trim();
  if (trimmed && valid.filter((b) => trimmed.includes(b.text.trim())).length < Math.ceil(valid.length * 0.5)) {
    return null;
  }
  const heights = valid.map((b) => Math.max(1, b.y1 - b.y0)).sort((a, b) => a - b);
  const medH = heights[Math.floor(heights.length / 2)] ?? 16;
  const sorted = [...valid].sort((a, b) => ((a.y0 + a.y1) - (b.y0 + b.y1)) / 2 || a.x0 - b.x0);

  const rawRows: Array<{ cy: number; n: number; items: OcrBox[] }> = [];
  for (const b of sorted) {
    const cy = (b.y0 + b.y1) / 2;
    const last = rawRows[rawRows.length - 1];
    if (last && Math.abs(cy - last.cy) <= Math.max(6, medH * 0.58)) {
      last.cy = (last.cy * last.n + cy) / (last.n + 1);
      last.n += 1;
      last.items.push(b);
    } else rawRows.push({ cy, n: 1, items: [b] });
  }
  if (rawRows.length < 2) return null;

  const mergeGap = Math.max(8, medH * 0.65);
  const cellRows: CellSpan[][] = rawRows.map((r) => {
    const cells: CellSpan[] = [];
    for (const b of [...r.items].sort((a, c) => a.x0 - c.x0)) {
      const t = b.text.trim(), prev = cells[cells.length - 1];
      if (prev && b.x0 - prev.x1 <= mergeGap) {
        prev.text = joinAdj(prev.text, t);
        prev.x1 = Math.max(prev.x1, b.x1);
      } else cells.push({ x0: b.x0, x1: Math.max(b.x0 + 1, b.x1), text: t });
    }
    return cells;
  });

  const multiRows = cellRows.filter((r) => r.length >= 2);
  if (multiRows.length === 0) return null;

  const bands: Array<{ x0: number; x1: number }> = [];
  const bandTol = Math.max(14, medH * 0.95);
  for (const row of [...multiRows].sort((a, b) => b.length - a.length)) {
    for (const c of row) {
      let bestIdx = -1, bestScore = -Infinity;
      for (let i = 0; i < bands.length; i++) {
        const bd = bands[i]!, ov = Math.min(c.x1, bd.x1) - Math.max(c.x0, bd.x0);
        const gap = ov >= 0 ? 0 : Math.max(c.x0 - bd.x1, bd.x0 - c.x1);
        if ((ov > 0 || gap <= bandTol) && (ov > 0 ? ov : -gap) > bestScore) {
          bestScore = ov > 0 ? ov : -gap; bestIdx = i;
        }
      }
      if (bestIdx >= 0) {
        bands[bestIdx]!.x0 = Math.min(bands[bestIdx]!.x0, c.x0);
        bands[bestIdx]!.x1 = Math.max(bands[bestIdx]!.x1, c.x1);
      } else {
        bands.push({ x0: c.x0, x1: c.x1 });
        bands.sort((a, b) => a.x0 - b.x0);
      }
    }
  }
  if (bands.length < 2) return null;

  return cellRows.map((row) => {
    const out = Array<string>(bands.length).fill('');
    for (const c of row) {
      let idx = 0, bestDist = Infinity;
      const cx = (c.x0 + c.x1) / 2;
      for (let i = 0; i < bands.length; i++) {
        const bd = bands[i]!, ov = Math.min(c.x1, bd.x1) - Math.max(c.x0, bd.x0);
        const dist = ov > 0 ? -ov * 100 : Math.min(Math.abs(cx - (bd.x0 + bd.x1) / 2), Math.abs(c.x0 - bd.x0));
        if (dist < bestDist) { bestDist = dist; idx = i; }
      }
      out[idx] = out[idx] ? joinAdj(out[idx]!, c.text) : c.text;
    }
    return out;
  });
}

export function extractOcrTableRows(text: string, boxes?: readonly OcrBox[], tsvText?: string): string[][] {
  const spatial = reconstructSpatialRows(text, boxes);
  if (spatial) return spatial;
  const useTsv = (!text.trim() && tsvText?.trim())
    || (tsvText?.includes('\t') && text.trim() && !text.includes('|') && tsvText.replace(/\s+/g, '') === text.replace(/\s+/g, ''));
  const lines = (useTsv ? tsvText! : text).split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  if (lines.length === 0) return [];

  let rows: string[][];
  if (lines.filter((l) => l.includes('|')).length >= Math.min(2, lines.length)) {
    rows = lines.filter((l) => !GFM_SEP_RE.test(l)).map((l) => l.replace(/^\|/, '').replace(/\|$/, '').split('|').map((c) => c.trim()));
  } else if (lines.some((l) => l.includes('\t'))) {
    rows = lines.map((l) => l.split('\t').map((c) => c.trim()));
  } else if (lines.some((l) => /[ \u3000]{2,}/.test(l))) {
    rows = lines.map((l) => l.split(/[ \u3000]{2,}/).map((c) => c.trim()));
  } else {
    const sp = lines.map((l) => l.split(/\s+/)), cols = sp[0]?.length ?? 0;
    rows = lines.length >= 2 && cols >= 2 && cols <= 8 && sp.every((r) => r.length === cols) ? sp : lines.map((l) => [l]);
  }
  const width = Math.max(0, ...rows.map((r) => r.length));
  return width === 0 ? [] : rows.map((r) => Array.from({ length: width }, (_, i) => r[i] ?? ''));
}

export function toMarkdownTable(text: string, boxes?: readonly OcrBox[], tsvText?: string): string {
  const rows = extractOcrTableRows(text, boxes, tsvText);
  if (rows.length === 0) return '';
  const esc = (c: string) => c.replace(/\r?\n/g, ' ').replace(/\|/g, '\\|').trim();
  const fmt = (r: string[]) => `| ${r.map(esc).join(' | ')} |`;
  return [fmt(rows[0]!), `| ${rows[0]!.map(() => '---').join(' | ')} |`, ...rows.slice(1).map(fmt)].join('\n');
}

export function toCsvTable(text: string, boxes?: readonly OcrBox[], tsvText?: string): string {
  const rows = extractOcrTableRows(text, boxes, tsvText);
  if (rows.length === 0) return '';
  const esc = (cell: string) => (/[",\r\n]/.test(cell) ? `"${cell.replace(/"/g, '""')}"` : cell);
  return rows.map((r) => r.map(esc).join(',')).join('\r\n');
}

function replaceRadical(expr: string): string {
  let out = expr;
  for (let pass = 0; pass < 6 && out.includes('√('); pass++) {
    const idx = out.indexOf('√(');
    let depth = 0, end = -1;
    for (let i = idx + 1; i < out.length; i++) {
      if (out[i] === '(') depth++;
      else if (out[i] === ')' && --depth === 0) { end = i; break; }
    }
    if (end < 0) break;
    out = `${out.slice(0, idx)}\\sqrt{${out.slice(idx + 2, end)}}${out.slice(end + 1)}`;
  }
  return out.replace(/√([A-Za-z0-9α-ωΓΔΘΛΞΠΣΦΨΩ]+)/g, '\\sqrt{$1}').replace(/√/g, '\\sqrt{}');
}

export function toLatexBlock(input: string): string {
  const raw = input.trim().replace(/^\$\$\s*([\s\S]*?)\s*\$\$$/, '$1').replace(/^\\\[\s*([\s\S]*?)\s*\\\]$/, '$1').trim();
  if (!raw) return '';
  const greekRe = new RegExp(Object.keys(GREEK_MAP).join('|'), 'g');
  const lines = raw.split(/\r?\n/).map((line) => {
    let s = replaceRadical(line.trim())
      .replace(/[⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼ⁿ]+/g, (m) => `^{${[...m].map((c) => SUP_MAP[c] ?? c).join('')}}`)
      .replace(/[₀₁₂₃₄₅₆₇₈₉₊₋₌]+/g, (m) => `_{${[...m].map((c) => SUB_MAP[c] ?? c).join('')}}`);
    for (const [re, rep] of TOKEN_PAIRS) s = s.replace(re, rep);
    s = s.replace(greekRe, (ch, off, str) => {
      const cmd = GREEK_MAP[ch] ?? ch;
      return cmd.startsWith('\\') && /[A-Za-z]/.test(str[off + ch.length] ?? '') ? `${cmd} ` : cmd;
    });
    return s.replace(/\s{2,}/g, ' ').trim();
  }).filter(Boolean);
  return lines.length === 0 ? '' : `$$\n${lines.join(' \\\\\n')}\n$$`;
}

export function detectCodeLanguage(input: string): string {
  const s = input.trim();
  if (/error\[E\d{4}\]|panicked at|thread '.*' panicked|\bfn\s+\w+|\blet\s+mut\b|cargo\s+\w+/m.test(s)) return 'rust';
  if (/Traceback \(most recent call last\)|File ".*", line \d+|\b(?:ModuleNotFoundError|AttributeError|KeyError|ValueError):|\bdef\s+\w+\s*\(/m.test(s)) return 'python';
  if (/FullyQualifiedErrorId|CategoryInfo|^PS [A-Z]:\\|At line:\d+ char:\d+/m.test(s)) return 'powershell';
  if (/Exception in thread "|at (?:java|javax|org|com)\.[A-Za-z0-9_$.]+\(|NullPointerException/m.test(s)) return 'java';
  if (/^goroutine \d+ \[|\.go:\d+\b|\bfunc\s+\w+\(/m.test(s)) return 'go';
  if (/\.tsx?:\d+|interface\s+[A-Z]\w*\s*\{|:\s*(?:string|number|boolean|unknown)\b/m.test(s)) return 'typescript';
  if (/\b(?:TypeError|ReferenceError|SyntaxError|RangeError):|\bat\s+[\w$.<>]+\s*\(.*:\d+:\d+\)|\bconst\s+\w+\s*=/m.test(s)) return 'javascript';
  if (/(?:^|\s)(?:bash|zsh|sh):\s|command not found|Permission denied|\bsudo\s+|\bsystemctl\s+/m.test(s)) return 'bash';
  if (/^[\[{][\s\S]*[\]}]$/m.test(s) && /"\w+"\s*:/.test(s)) return 'json';
  return 'text';
}

export function toFencedCodeBlock(input: string, langHint?: string): string {
  const raw = input.trim().replace(/^`{3,}[A-Za-z0-9_-]*\r?\n([\s\S]*?)\r?\n`{3,}$/, '$1').trimEnd();
  if (!raw.trim()) return '';
  const fence = raw.includes('```') ? '````' : '```';
  return `${fence}${(langHint || detectCodeLanguage(raw)).trim()}\n${raw}\n${fence}`;
}

export function detectOcrContentKind(text: string, boxes?: readonly OcrBox[], tsvText?: string): OcrContentKind {
  const s = text.trim();
  if (!s) return 'prose';
  if (
    /Traceback \(most recent call last\)|error\[E\d{4}\]|panicked at|Exception in thread |\b(?:TypeError|ReferenceError|SyntaxError|ValueError|KeyError|ModuleNotFoundError|NullPointerException|Segmentation fault)\b|command not found|Permission denied|FullyQualifiedErrorId/i.test(s)
    || /^\s*at\s+[\w$.<>]+\s*\(.*:\d+:\d+\)/m.test(s)
    || /\b[\w./\\-]+\.(?:rs|py|ts|tsx|js|go|java|c|cpp|svelte):\d+(?::\d+)?\b/.test(s)
  ) return 'error_code';
  const lines = s.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const sp = reconstructSpatialRows(s, boxes);
  const hasMultiTable = Boolean(
    (sp && sp.length >= 2 && sp.filter((r) => r.filter(Boolean).length >= 2).length >= 2)
    || (lines.length >= 2 && (
      lines.filter((l) => l.includes('|')).length >= 2
      || lines.filter((l) => l.includes('\t')).length >= 2
      || (tsvText && tsvText.split(/\r?\n/).filter((l) => l.includes('\t')).length >= 2 && tsvText.replace(/\s+/g, '') === s.replace(/\s+/g, ''))
      || lines.filter((l) => /[ \u3000]{2,}/.test(l)).length >= 2
    )),
  );
  const hasFormula = MATH_SYM_RE.test(s) || GREEK_RE.test(s) || LATEX_CMD_RE.test(s)
    || (lines.length <= 4 && /[A-Za-z0-9)\]]\s*=\s*[-+A-Za-z0-9(\\√]/.test(s) && /[\^_/*+-]/.test(s));
  if (hasMultiTable && (!hasFormula || lines.length >= 3)) return 'table';
  if (hasFormula && s.length <= 420) return 'formula';
  if (hasMultiTable) return 'table';
  if (lines.length >= 2 && lines.filter((l) => /[{}();]|=>|^\s*(?:fn|def|const|let|import|return)\b/.test(l)).length >= 2) return 'error_code';
  return 'prose';
}
