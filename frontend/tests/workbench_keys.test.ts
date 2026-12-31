import { beforeEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import ClipboardApp from '../src/apps/clipboard/ClipboardApp.svelte';
import TranslatorApp from '../src/apps/translator/TranslatorApp.svelte';
import NotesApp from '../src/apps/notes/NotesApp.svelte';
import { buildClipboardShortcuts, buildNotesShortcuts, buildTranslatorShortcuts } from '../src/apps/clipboard/workbenchUx';
import { setupMockWebView } from './testHelpers';

describe('Workbench keyboard & shortcut parity (Wave 3)', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="app"></div>';
    document.body.className = '';
  });

  it('ClipboardApp Ctrl+Enter pastes back text via copy_and_paste and images via copy_image(paste=true)', async () => {
    const { posted } = setupMockWebView();
    window.__TOMOYO_CLIP_INIT__ = {
      theme: 'light',
      items: [
        { key: 'hello-txt', kind: 'text', text: 'hello world', subtype: 'text', pinned: false, captured_at: 100 },
        { key: 'img-1', kind: 'image', image_path: 'C:\\tmp\\a.png', subtype: 'image', pinned: false, captured_at: 99 },
      ],
      total: 2,
      counts: { all: 2, pinned: 0, text: 1, image: 1, link: 0, color: 0, code: 0, files: 0 },
    };
    window.tomoyo = { theme: 'light', callPlugin: (async () => ({ ok: true, items: [], total: 2 })) as NonNullable<typeof window.tomoyo>['callPlugin'] };
    const app = mount(ClipboardApp, { target: document.getElementById('app')! });
    flushSync();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, cancelable: true }));
    expect(posted).toContainEqual({ cmd: 'copy_and_paste', text: 'hello world' });

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true }));
    flushSync();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', ctrlKey: true, cancelable: true }));
    expect(posted).toContainEqual({ cmd: 'copy_image', path: 'C:\\tmp\\a.png', paste: true });

    expect(buildClipboardShortcuts({ hasCurrent: true, hasFilters: false })[0].keys).toBe('Ctrl+Enter');
    unmount(app);
  });

  it('TranslatorApp supports unfocused global paste and drawer ArrowDown + Enter entry load', async () => {
    setupMockWebView();
    let translatedCount = 0;
    const trHist = [
      { source: 'first word', translated: '首词', engine: 'mymemory', target_lang: 'zh-Hans' },
      { source: 'second word', translated: '次词', engine: 'mymemory', target_lang: 'zh-Hans' },
    ];
    window.__TOMOYO_TR_INIT__ = {
      theme: 'dark',
      text: '',
      target_lang: 'zh-Hans',
      history: trHist,
      wordbook: [],
    };
    window.tomoyo = {
      theme: 'dark',
      callPlugin: (async (method: string) => {
        if (method === 'translate') {
          translatedCount++;
          return { data: { source_text: 'x', target_lang: 'zh-Hans', results: [] }, store: {} };
        }
        return { text: '', history: trHist, wordbook: [] };
      }) as NonNullable<typeof window.tomoyo>['callPlugin'],
    };
    const app = mount(TranslatorApp, { target: document.getElementById('app')! });
    flushSync();

    const pasteEv = new Event('paste', { cancelable: true }) as ClipboardEvent;
    Object.defineProperty(pasteEv, 'clipboardData', { value: { getData: () => 'hello paste' } });
    document.body.dispatchEvent(new FocusEvent('focus'));
    window.dispatchEvent(pasteEv);
    flushSync();
    expect(translatedCount).toBeGreaterThanOrEqual(1);

    const histBtn = Array.from(document.querySelectorAll('button')).find((b) => b.textContent?.includes('历史'));
    histBtn?.click();
    flushSync();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true }));
    flushSync();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', cancelable: true }));
    flushSync();
    const ta = document.querySelector('textarea') as HTMLTextAreaElement | null;
    expect(ta?.value).toBe('second word');

    expect(buildTranslatorShortcuts({ hasSource: true, hasResult: false, drawerOpen: true, drawerFilterActive: true }).at(-1)?.label).toBe('清空筛选');
    unmount(app);
  });

  it('NotesApp hides Del hint while editing and closes on single Esc from empty search input', async () => {
    const { posted } = setupMockWebView();
    window.tomoyo = {
      theme: 'dark',
      callPlugin: (async (method: string) => {
        if (method === 'list') {
          return {
            ok: true,
            notes: [{ file_name: 'a.md', title: 'Alpha', body: 'body', tags: [], pinned: false, archived: false, path: 'a.md', updated_at: 100 }],
            tags: [], total: 1, pinned_count: 0, todo_notes_count: 0, archived_count: 0, notes_dir: '',
          };
        }
        return { ok: true };
      }) as NonNullable<typeof window.tomoyo>['callPlugin'],
    };
    const app = mount(NotesApp, { target: document.getElementById('app')! });
    await Promise.resolve();
    await Promise.resolve();
    flushSync();

    const hintsInEditor = buildNotesShortcuts({ hasNote: true, inEditor: true });
    expect(hintsInEditor.some((h) => h.keys === 'Del')).toBe(false);

    const search = document.querySelector('input[type="search"]') as HTMLInputElement | null;
    search?.focus();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    await Promise.resolve();
    expect(posted.some((m) => m.cmd === 'close')).toBe(true);
    unmount(app);
  });
});
