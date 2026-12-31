import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import ClipboardApp from '../src/apps/clipboard/ClipboardApp.svelte';
import {
  buildClipboardShortcuts,
  buildMergeShortcuts,
  buildNotesShortcuts,
  buildOcrShortcuts,
  buildTranslatorShortcuts,
  isTextEntryTarget,
  resolveWorkbenchLang,
  shouldFocusSearchShortcut,
  type WorkbenchLang,
} from '../src/apps/clipboard/workbenchUx';
import MergeApp from '../src/apps/merge/MergeApp.svelte';
import NotesApp from '../src/apps/notes/NotesApp.svelte';
import OcrApp from '../src/apps/ocr/OcrApp.svelte';
import TranslatorApp from '../src/apps/translator/TranslatorApp.svelte';

function setupMockWebView() {
  const posted: Array<Record<string, unknown>> = [];
  window.chrome = {
    webview: {
      postMessage: (raw: string) => {
        const parsed = JSON.parse(raw) as Record<string, unknown>;
        posted.push(parsed);
        if (parsed.cmd === 'report_js_error') {
          throw new Error(`Reported JS error: ${String(parsed.message)}`);
        }
      },
      addEventListener: () => {},
      removeEventListener: () => {},
    },
  };
  return { posted };
}

describe('Stage 3: Five Workbenches Dynamic Footer, Keyboard Routing & Progressive Disclosure', () => {
  const mountedApps: Array<Record<string, unknown>> = [];
  function mountClean<T extends Record<string, unknown>>(Comp: Parameters<typeof mount>[0], props?: Record<string, unknown>): T {
    const inst = mount(Comp, { target: document.getElementById('app')!, ...(props ? { props } : {}) }) as T;
    mountedApps.push(inst);
    return inst;
  }

  beforeEach(() => {
    document.body.innerHTML = '<div id="app"></div>';
    document.body.className = '';
    document.documentElement.lang = '';
    window.__TOMOYO_CLIP_INIT__ = undefined;
    window.__TOMOYO_TR_INIT__ = undefined;
    window.__TOMOYO_OCR_DATA__ = undefined;
    window.tomoyo = undefined;
  });

  afterEach(() => {
    while (mountedApps.length > 0) {
      const inst = mountedApps.pop();
      if (inst) unmount(inst);
    }
  });

  it('enforces 2-4 contextual shortcuts across empty vs populated states in zh and en', () => {
    for (const lang of ['zh', 'en'] as WorkbenchLang[]) {
      const cbEmpty = buildClipboardShortcuts({ lang, hasCurrent: false, hasFilters: false });
      const cbFiltered = buildClipboardShortcuts({ lang, hasCurrent: false, hasFilters: true });
      const cbPopulated = buildClipboardShortcuts({ lang, hasCurrent: true, hasFilters: false });
      const cbImport = buildClipboardShortcuts({ lang, hasCurrent: true, hasFilters: false, importOpen: true });

      const trEmpty = buildTranslatorShortcuts({ lang, hasSource: false, hasResult: false });
      const trTyped = buildTranslatorShortcuts({ lang, hasSource: true, hasResult: false });
      const trReady = buildTranslatorShortcuts({ lang, hasSource: true, hasResult: true, drawerOpen: true });

      const ntEmpty = buildNotesShortcuts({ lang, hasNote: false });
      const ntClean = buildNotesShortcuts({ lang, hasNote: true, dirty: false });
      const ntDirty = buildNotesShortcuts({ lang, hasNote: true, dirty: true, hasFilter: true });

      const ocrEmpty = buildOcrShortcuts({ lang, hasText: false });
      const ocrReady = buildOcrShortcuts({ lang, hasText: true, hasBoxes: true });

      const mgEmpty = buildMergeShortcuts({ lang, itemCount: 0 });
      const mgSingle = buildMergeShortcuts({ lang, itemCount: 1 });
      const mgReady = buildMergeShortcuts({ lang, itemCount: 2, hasOverlay: true });

      const allSets = [
        cbEmpty, cbFiltered, cbPopulated, cbImport,
        trEmpty, trTyped, trReady,
        ntEmpty, ntClean, ntDirty,
        ocrEmpty, ocrReady,
        mgEmpty, mgSingle, mgReady,
      ];
      for (const hints of allSets) {
        expect(hints.length).toBeGreaterThanOrEqual(2);
        expect(hints.length).toBeLessThanOrEqual(4);
      }

      // Empty states omit invalid primary/copy/delete actions
      expect(cbEmpty.some((h) => h.id === 'copy' || h.id === 'delete')).toBe(false);
      expect(cbPopulated.map((h) => h.id)).toEqual(['paste', 'search', 'delete', 'esc']);
      expect(trEmpty.some((h) => h.id === 'copy' || h.id === 'translate')).toBe(false);
      expect(trReady.some((h) => h.id === 'copy')).toBe(true);
      expect(ntEmpty.some((h) => h.id === 'delete' || h.id === 'paste')).toBe(false);
      expect(ntDirty[0]?.id).toBe('save');
      expect(ntClean[0]?.id).toBe('paste');
      expect(ocrEmpty.some((h) => h.id === 'copy')).toBe(false);
      expect(ocrReady.some((h) => h.id === 'copy' && h.keys === 'Ctrl+Shift+C')).toBe(true);
      expect(mgSingle.some((h) => h.id === 'export' || h.id === 'copy')).toBe(false);
      expect(mgReady.map((h) => h.id)).toEqual(['export', 'copy', 'paste', 'esc']);
    }

    expect(buildClipboardShortcuts({ lang: 'en', hasCurrent: true, hasFilters: false })[1]?.label).toBe('Search');
    expect(buildClipboardShortcuts({ lang: 'zh', hasCurrent: true, hasFilters: false })[1]?.label).toBe('搜索');
    expect(resolveWorkbenchLang('en-US')).toBe('en');
    expect(resolveWorkbenchLang(undefined, 'zh-CN')).toBe('zh');
  });

  it('routes / and Ctrl+F to search only when safe (never stealing / from inputs or textareas)', () => {
    const div = document.createElement('div');
    const inp = document.createElement('input');
    const ta = document.createElement('textarea');
    const ce = document.createElement('div');
    ce.setAttribute('contenteditable', 'true');

    expect(isTextEntryTarget(div)).toBe(false);
    expect(isTextEntryTarget(inp)).toBe(true);
    expect(isTextEntryTarget(ta)).toBe(true);
    expect(isTextEntryTarget(ce)).toBe(true);

    expect(shouldFocusSearchShortcut({ key: '/', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: div })).toBe(true);
    expect(shouldFocusSearchShortcut({ key: '/', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: ta })).toBe(false);
    expect(shouldFocusSearchShortcut({ key: 'f', ctrlKey: true, metaKey: false, altKey: false, shiftKey: false, target: ta })).toBe(true);
  });

  it('ClipboardApp supports / search focus, progressive disclosure, and multi-step Esc unpeeling', async () => {
    const { posted } = setupMockWebView();
    window.__TOMOYO_CLIP_INIT__ = {
      theme: 'dark',
      language: 'en',
      total: 1,
      items: [{ key: 'c1', kind: 'text', subtype: 'text', preview: 'alpha', text: 'alpha', ts: 1700000000, pinned: false, tag: '', note: '', source_app: 'code' }],
    };
    window.tomoyo = {
      theme: 'dark',
      callPlugin: (async () => ({
        total: 1,
        items: [{ key: 'c1', kind: 'text', subtype: 'text', preview: 'alpha', text: 'alpha', ts: 1700000000, pinned: false, tag: '', note: '', source_app: 'code' }],
      })) as <T = unknown>() => Promise<T>,
    };

    const app = mountClean(ClipboardApp);
    flushSync();

    expect(document.querySelector('[data-wb-footer="clipboard"]')).not.toBeNull();
    expect(document.body.textContent).toContain('Clipboard Workbench');
    // Secondary backup/clear controls stay tucked behind Manage progressive disclosure
    expect(document.querySelector('[data-cb-manage]')).toBeNull();

    // `/` outside inputs focuses the search input
    window.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true }));
    flushSync();
    const searchInput = document.querySelector<HTMLInputElement>('.cb-search input')!;
    expect(document.activeElement).toBe(searchInput);

    // Activate search query + open Manage strip -> Esc unpeels Manage -> Esc clears filter -> Esc closes
    searchInput.value = 'alpha';
    searchInput.dispatchEvent(new Event('input', { bubbles: true }));
    const manageBtn = [...document.querySelectorAll<HTMLButtonElement>('header button')].find((b) => b.textContent?.includes('Manage'))!;
    manageBtn.click();
    flushSync();
    expect(document.querySelector('[data-cb-manage]')).not.toBeNull();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(document.querySelector('[data-cb-manage]')).toBeNull();
    expect(posted.some((m) => m.cmd === 'close')).toBe(false);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(searchInput.value).toBe('');
    expect(posted.some((m) => m.cmd === 'close')).toBe(false);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(posted.some((m) => m.cmd === 'close')).toBe(true);

    unmount(app);
    mountedApps.pop();
  });

  it('TranslatorApp & NotesApp render calm empty states, / search routing, and Esc drawer/filter unpeel', async () => {
    const { posted } = setupMockWebView();
    window.__TOMOYO_TR_INIT__ = {
      theme: 'dark',
      language: 'en',
      text: '',
      wordbook: [{ word: 'calm', translation: '平静', note: 'Google' }],
    };
    const tr = mountClean(TranslatorApp);
    flushSync();

    expect(document.querySelector('[data-wb-footer="translator"]')).not.toBeNull();
    expect(document.querySelector('[data-wb-empty="translator"]')?.textContent).toContain('Ctrl+Enter');
    expect(document.querySelector('[data-tr-options]')).toBeNull();

    // Open Wordbook drawer and type drawer filter -> Esc clears filter -> Esc closes drawer -> Esc closes window
    const wbBtn = [...document.querySelectorAll<HTMLButtonElement>('header button')].find((b) => b.textContent?.includes('Wordbook'))!;
    wbBtn.click();
    flushSync();
    const drawerInput = document.querySelector<HTMLInputElement>('aside.drawer input')!;
    drawerInput.value = 'ca';
    drawerInput.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(document.querySelector('aside.drawer')).not.toBeNull();
    expect(drawerInput.value).toBe('');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(document.querySelector('aside.drawer')).toBeNull();
    expect(posted.some((m) => m.cmd === 'close')).toBe(false);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(posted.some((m) => m.cmd === 'close')).toBe(true);
    unmount(tr);
    mountedApps.pop();

    // NotesApp in English: calm empty state (no raw YAML/sync_dir jargon), `/` focuses search, Esc clears filter before close
    posted.length = 0;
    document.body.innerHTML = '<div id="app"></div>';
    window.tomoyo = {
      theme: 'dark',
      callPlugin: (async () => ({ notes: [], tags: [], total: 0 })) as <T = unknown>() => Promise<T>,
    };
    const nt = mountClean(NotesApp, { lang: 'en' });
    await new Promise((r) => setTimeout(r, 10));
    flushSync();

    expect(document.querySelector('[data-wb-footer="notes"]')).not.toBeNull();
    const emptyText = document.querySelector('[data-wb-empty="notes-editor"]')?.textContent || '';
    expect(emptyText).toContain('Saved automatically');
    expect(emptyText).not.toContain('YAML');
    expect(emptyText).not.toContain('sync_dir');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: '/', bubbles: true, cancelable: true }));
    flushSync();
    const noteSearch = document.querySelector<HTMLInputElement>('header input')!;
    expect(document.activeElement).toBe(noteSearch);

    noteSearch.value = 'roadmap';
    noteSearch.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(noteSearch.value).toBe('');
    expect(posted.some((m) => m.cmd === 'close')).toBe(false);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    await new Promise((r) => setTimeout(r, 10));
    flushSync();
    expect(posted.some((m) => m.cmd === 'close')).toBe(true);
    unmount(nt);
    mountedApps.pop();
  });

  it('OcrApp & MergeApp adapt dynamic footer shortcuts and unpeel progressive-disclosure menus on Esc', async () => {
    const { posted } = setupMockWebView();
    window.__TOMOYO_OCR_DATA__ = { theme: 'dark', language: 'zh', text: '' };
    const ocr = mountClean(OcrApp);
    flushSync();

    expect(document.querySelectorAll('[data-wb-footer="ocr"] [data-shortcut-id]').length).toBe(2);
    const toolsBtn = [...document.querySelectorAll<HTMLButtonElement>('header button')].find((b) => b.textContent?.includes('更多处理'))!;
    toolsBtn.click();
    flushSync();
    expect(document.querySelector('[data-ocr-more]')?.classList.contains('is-open')).toBe(true);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(document.querySelector('[data-ocr-more]')?.classList.contains('is-open')).toBe(false);
    expect(posted.some((m) => m.cmd === 'close')).toBe(false);
    unmount(ocr);
    mountedApps.pop();

    document.body.innerHTML = '<div id="app"></div>';
    let copiedOnly = false;
    window.tomoyo = {
      theme: 'light',
      initialQuery: JSON.stringify({ paths: ['1.png', '2.png'] }),
      callPlugin: (async (method: string, params?: unknown) => {
        const p = (params ?? {}) as Record<string, unknown>;
        if (method === 'inspect_images') {
          return {
            ok: true,
            items: [
              { path: '1.png', name: '1.png', width: 400, height: 300, bytes: 1024, mtime_secs: 1, thumb_data_url: '' },
              { path: '2.png', name: '2.png', width: 400, height: 300, bytes: 1024, mtime_secs: 2, thumb_data_url: '' },
            ],
          };
        }
        if (method === 'execute_merge' && p.save === false) copiedOnly = true;
        return { ok: true, width: 400, height: 600, full_width: 400, full_height: 600, count: 2, preview_data_url: 'data:image/png;base64,AA==' };
      }) as <T = unknown>(method: string, params?: unknown) => Promise<T>,
    };
    const mg = mountClean(MergeApp, { lang: 'en' });
    await new Promise((r) => setTimeout(r, 30));
    flushSync();

    expect(document.querySelectorAll('[data-wb-footer="merge"] [data-shortcut-id]').length).toBe(4);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'c', ctrlKey: true, cancelable: true }));
    await new Promise((r) => setTimeout(r, 15));
    expect(copiedOnly).toBe(true);
    unmount(mg);
    mountedApps.pop();
  });
});
