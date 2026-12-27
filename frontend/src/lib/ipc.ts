// Typed WebView2 bridge, theme synchronization, and global error telemetry.

declare global {
  interface Window {
    chrome?: {
      webview?: {
        postMessage(msg: string): void;
        addEventListener(type: 'message', listener: (ev: { data: unknown }) => void): void;
        removeEventListener?(type: 'message', listener: (ev: { data: unknown }) => void): void;
      };
    };
    __TOMOYO_SETTINGS_INIT__?: unknown;
    __TOMOYO_TR_INIT__?: unknown;
    __TOMOYO_CLIP_INIT__?: unknown;
    __TOMOYO_OCR_DATA__?: unknown;
    tomoyo?: {
      version?: string;
      platform?: string;
      pluginId?: string;
      initialQuery?: string;
      theme?: string;
      isDarkColors?: () => boolean;
      callPlugin?: <T = unknown>(method: string, params?: unknown) => Promise<T>;
      onEnter?: (cb: (action: { code?: string; type?: string; payload?: string; initial?: boolean }) => void) => void;
    };
  }
}

export function postHost(msg: Record<string, unknown>): void {
  try {
    window.chrome?.webview?.postMessage(JSON.stringify(msg));
  } catch {
    // Running outside WebView2 (e.g. unit tests)
  }
}

export function subscribeHost(handler: (data: Record<string, unknown>) => void): () => void {
  const wv = window.chrome?.webview;
  if (!wv) return () => {};
  const listener = (ev: { data: unknown }) => {
    let data = ev.data;
    if (typeof data === 'string') {
      try {
        data = JSON.parse(data);
      } catch {
        return;
      }
    }
    if (data && typeof data === 'object' && 'event' in data) {
      handler(data as Record<string, unknown>);
    }
  };
  wv.addEventListener('message', listener);
  return () => {
    wv.removeEventListener?.('message', listener);
  };
}

export function installErrorTelemetry(source: string): void {
  window.addEventListener('error', (e) => {
    postHost({
      cmd: 'report_js_error',
      message: String(e.message || 'error'),
      source,
      line: e.lineno || 0,
    });
  });
  window.addEventListener('unhandledrejection', (e) => {
    postHost({
      cmd: 'report_js_error',
      message: String(e.reason || 'unhandledrejection'),
      source,
      line: 0,
    });
  });
}

export function applyThemeClass(theme: string): void {
  const norm = (theme || 'dark').toLowerCase();
  document.body.classList.remove('theme-dark', 'theme-midnight');
  if (norm === 'dark') document.body.classList.add('theme-dark');
  else if (norm === 'midnight') document.body.classList.add('theme-midnight');
  document.documentElement.style.colorScheme = norm === 'light' ? 'light' : 'dark';
}

const DEFAULT_FONT_STACK = '"Microsoft YaHei UI", "PingFang SC", "HarmonyOS Sans SC", "MiSans", "Noto Sans CJK SC", system-ui, sans-serif';

export function formatFontStack(family?: string): string {
  const clean = (family || '')
    .split(',')
    .map((s) => s.trim().replace(/["'\\;{}]/g, ''))
    .filter(Boolean)
    .map((s) => `"${s}"`);
  return clean.length ? `${clean.join(', ')}, ${DEFAULT_FONT_STACK}` : DEFAULT_FONT_STACK;
}

const isCjkFace = (f: string) => /[^\x00-\x7F]|\b(sc|tc|cjk|gb)\b|wenkai|harmony|sarasa|misans|pingfang|yahei|jhenghei|source han|maple mono nf cn/i.test(f);

export function resolveLiveFontFace(stack: string | undefined, installed: string[]): string {
  const raw = (stack || '').trim();
  if (!raw || !installed.length) return '';
  const hits = raw.split(',').map((s) => s.trim()).filter(Boolean)
    .map((c) => installed.find((f) => f.toLowerCase() === c.toLowerCase())).filter(Boolean) as string[];
  return raw.includes(',') ? (hits.find(isCjkFace) ?? '') : (hits.find(isCjkFace) ?? hits[0] ?? '');
}

export function applyTypographyFont(family?: string, installed: string[] = []): void {
  const root = document.documentElement;
  if (!root) return;
  const raw = (family || '').trim();
  if (!raw) { root.style.removeProperty('--font-ui'); return; }
  if (installed.length) {
    const resolved = resolveLiveFontFace(raw, installed);
    if (resolved) root.style.setProperty('--font-ui', formatFontStack(resolved));
    else root.style.removeProperty('--font-ui');
    return;
  }
  root.style.setProperty('--font-ui', formatFontStack(raw));
}
