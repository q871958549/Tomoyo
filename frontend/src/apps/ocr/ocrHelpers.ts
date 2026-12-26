export interface OcrBox {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  text: string;
  line_idx: number;
  conf: number;
}

export interface OcrBoot {
  theme?: string;
  language?: string;
  lang?: string;
  text?: string;
  raw_text?: string;
  tsv_text?: string;
  boxes?: OcrBox[];
  image_path?: string;
  image_url?: string;
  lang_tag?: string;
  lang_note?: string;
  src_dims?: [number, number];
  proc_dims?: [number, number];
  elapsed_ms?: number;
  ppocr_installed?: boolean;
}

export function formatOcrDims(src?: [number, number], proc?: [number, number]): string {
  const s = src || [0, 0];
  const p = proc || s;
  return s[0] !== p[0] || s[1] !== p[1] ? `${s[0]}×${s[1]} → ${p[0]}×${p[1]}` : `${s[0]}×${s[1]}`;
}

export function formatOcrTsv(tsvText: string | undefined, currentText: string): string {
  return tsvText || currentText.split(/\r?\n/).map((l) => l.trim().replace(/ {2,}/g, '\t')).join('\r\n');
}

export function mergeOcrSingleLine(input: string): string {
  return input.split(/\r?\n/).map((s) => s.trim()).filter(Boolean).join(' ');
}

export function stripOcrBlankLines(input: string): string {
  return input.split(/\r?\n/).map((s) => s.trimEnd()).filter((s) => s.trim().length > 0).join('\n');
}

export function computeOcrBoxSelection(
  fullText: string,
  box: OcrBox,
): { start: number; end: number; lineIdx: number } {
  const lines = fullText.split('\n');
  let idx = Math.max(0, Math.min(box.line_idx, Math.max(0, lines.length - 1)));
  let start = 0;
  let end = 0;
  const trimmed = box.text.trim();
  if (trimmed && lines[idx]?.includes(trimmed)) {
    for (let k = 0; k < idx; k++) start += lines[k]!.length + 1;
    end = start + lines[idx]!.replace(/\r$/, '').length;
  } else if (trimmed) {
    const pos = fullText.indexOf(trimmed);
    if (pos >= 0) {
      start = pos;
      end = pos + trimmed.length;
      idx = fullText.slice(0, pos).split('\n').length - 1;
    } else {
      for (let k = 0; k < idx; k++) start += lines[k]!.length + 1;
      end = start + (lines[idx] ?? '').replace(/\r$/, '').length;
    }
  }
  return { start, end, lineIdx: idx };
}
