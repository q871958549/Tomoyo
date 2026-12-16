import { beforeEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import TranslatorApp from '../src/apps/translator/TranslatorApp.svelte';
import ClipboardApp from '../src/apps/clipboard/ClipboardApp.svelte';

function setupMockWebView() {
  const posted: Array<Record<string, unknown>> = [];
  window.chrome = {
    webview: {
      postMessage: (raw: string) => { posted.push(JSON.parse(raw) as Record<string, unknown>); },
      addEventListener: () => {},
      removeEventListener: () => {},
    },
  };
  return { posted };
}

describe('Workbenches Wave 1-4 UX & IPC regressions', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="app"></div>';
    document.body.className = '';
  });

  it('TranslatorApp drops stale async responses and swaps languages cleanly', async () => {
    setupMockWebView();
    let resolveSlow!: (v: unknown) => void;
    let callN = 0;
    window.__TOMOYO_TR_INIT__ = undefined;
    window.tomoyo = {
      theme: 'dark',
      callPlugin: (async (method: string, params?: unknown) => {
        const p = (params ?? {}) as Record<string, unknown>;
        if (method === 'get_init') {
          return { text: '', src_lang: 'en', tgt_lang: 'zh-Hans', engines: ['google'], history: [], wordbook: [] };
        }
        if (method === 'translate') {
          callN += 1;
          if (callN === 1) return new Promise<unknown>((r) => { resolveSlow = r; });
          return {
            data: { source_text: p.text, target_lang: p.target_lang, results: [{ engine_name: 'Google', ok: true, translated: 'NEW_FAST_RESULT', detected_lang: 'en', elapsed_ms: 10 }] },
            store: { history: [], wordbook: [] },
          };
        }
        return { ok: true };
      }) as <T = unknown>(method: string, params?: unknown) => Promise<T>,
      onEnter: () => {},
    };

    const app = mount(TranslatorApp, { target: document.getElementById('app')! });
    await new Promise((r) => setTimeout(r, 15));
    flushSync();

    const ta = document.querySelector<HTMLTextAreaElement>('.src-card textarea')!;
    const trBtn = [...document.querySelectorAll<HTMLButtonElement>('header button')].find((b) => b.textContent?.includes('翻译'))!;
    ta.value = 'first';
    ta.dispatchEvent(new Event('input', { bubbles: true }));
    trBtn.click();
    ta.value = 'second';
    ta.dispatchEvent(new Event('input', { bubbles: true }));
    trBtn.click();
    await new Promise((r) => setTimeout(r, 15));
    flushSync();

    resolveSlow({ data: { source_text: 'first', target_lang: 'zh-Hans', results: [{ engine_name: 'Google', ok: true, translated: 'STALE_OLD_RESULT', elapsed_ms: 99 }] }, store: { history: [], wordbook: [] } });
    await new Promise((r) => setTimeout(r, 15));
    flushSync();
    expect(document.body.textContent).toContain('NEW_FAST_RESULT');
    expect(document.body.textContent).not.toContain('STALE_OLD_RESULT');

    const swapBtn = document.querySelector<HTMLButtonElement>('button[title="互换语言"]')!;
    swapBtn.click();
    await new Promise((r) => setTimeout(r, 15));
    flushSync();
    window.tomoyo = undefined;
    unmount(app);
  });

  it('ClipboardApp dispatches copy_image, copy_files, and requires 2-step confirmation to delete', async () => {
    const { posted } = setupMockWebView();
    const rpcCalls: string[] = [];
    window.__TOMOYO_CLIP_INIT__ = {
      theme: 'dark',
      focus_key: 'img:1',
      items: [
        { key: 'img:1', kind: 'image', subtype: 'image', preview: 'shot.png', image_path: 'C:\\shot.png', ts: 200, pinned: false, tag: '', note: '', source_app: 'Paint' },
        { key: 'f:1', kind: 'files', subtype: 'files', preview: '2 files', text: 'C:\\a.txt\nC:\\b.txt', files: ['C:\\a.txt', 'C:\\b.txt'], ts: 100, pinned: false, tag: '', note: '', source_app: 'Explorer' },
      ],
    };
    window.tomoyo = {
      theme: 'dark',
      callPlugin: (async (method: string) => {
        rpcCalls.push(method);
        return { ok: true };
      }) as <T = unknown>(method: string) => Promise<T>,
      onEnter: () => {},
    };

    const app = mount(ClipboardApp, { target: document.getElementById('app')! });
    await new Promise((r) => setTimeout(r, 10));
    flushSync();

    const copyBtn = () => [...document.querySelectorAll<HTMLButtonElement>('.det-head button')].find((b) => b.textContent?.trim() === '复制')!;
    copyBtn().click();
    expect(posted.some((m) => m.cmd === 'copy_image' && m.path === 'C:\\shot.png')).toBe(true);

    document.querySelector<HTMLElement>('[data-clip-key="f:1"]')?.click();
    flushSync();
    copyBtn().click();
    expect(posted.some((m) => m.cmd === 'copy_files' && Array.isArray(m.paths) && m.paths.length === 2)).toBe(true);

    const delBtn = document.querySelector<HTMLButtonElement>('button[title="删除记录"]')!;
    delBtn.click();
    flushSync();
    expect(delBtn.textContent).toContain('确认');
    expect(rpcCalls).not.toContain('delete');
    delBtn.click();
    await new Promise((r) => setTimeout(r, 10));
    expect(rpcCalls).toContain('delete');

    window.__TOMOYO_CLIP_INIT__ = undefined;
    window.tomoyo = undefined;
    unmount(app);
  });
});
