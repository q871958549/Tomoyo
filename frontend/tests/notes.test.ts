import { beforeEach, describe, expect, it } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import NotesApp from '../src/apps/notes/NotesApp.svelte';
import type { NoteItem } from '../src/apps/notes/types';

function setupWebView() {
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

function makeNote(file: string, title: string, body: string): NoteItem {
  return {
    file_name: file,
    path: `C:\\Notes\\${file}`,
    title,
    snippet: body,
    body,
    tags: [],
    pinned: false,
    archived: false,
    created_secs: 1700000000,
    modified_secs: 1700000000,
    source: 'local',
    todo_open: 0,
    todo_done: 0,
    wikilinks: [],
    backlinks: [],
  };
}

describe('NotesApp WebView workbench', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="app"></div>';
    document.body.className = '';
  });

  it('flushes dirty note before switching notes without clobbering target draft, flushes on Esc, and guards delete with 2 steps', async () => {
    const { posted } = setupWebView();
    const n1 = makeNote('n1.md', '第一篇', '初始内容一');
    const n2 = makeNote('n2.md', '第二篇', '初始内容二');
    const rpcCalls: Array<{ method: string; params: Record<string, unknown> }> = [];
    let releaseSlowSave!: () => void;

    window.tomoyo = {
      theme: 'dark',
      initialQuery: 'n1.md',
      callPlugin: (async (method: string, params?: unknown) => {
        const p = (params ?? {}) as Record<string, unknown>;
        rpcCalls.push({ method, params: p });
        if (method === 'list') {
          return { notes: [n1, n2], tags: [], notes_dir: 'C:\\Notes', total: 2, pinned_count: 0, todo_notes_count: 0, archived_count: 0 };
        }
        if (method === 'save' && p.file_name === 'n1.md') {
          await new Promise<void>((res) => { releaseSlowSave = res; });
          n1.title = String(p.title ?? n1.title);
          n1.body = String(p.body ?? n1.body);
          return { ok: true, note: { ...n1 } };
        }
        if (method === 'save' && p.file_name === 'n2.md') {
          n2.title = String(p.title ?? n2.title);
          n2.body = String(p.body ?? n2.body);
          return { ok: true, note: { ...n2 } };
        }
        return { ok: true };
      }) as <T = unknown>(method: string, params?: unknown) => Promise<T>,
      onEnter: () => {},
    };

    const app = mount(NotesApp, { target: document.getElementById('app')! });
    await new Promise((r) => setTimeout(r, 15));
    flushSync();

    const titleEl = document.querySelector<HTMLInputElement>('input.ne-title')!;
    const bodyEl = document.querySelector<HTMLTextAreaElement>('textarea.ne-ta')!;
    expect(titleEl.value).toBe('第一篇');

    // Edit note 1 so it becomes dirty, then switch to note 2 via ArrowDown before save completes.
    titleEl.value = '第一篇·已改';
    titleEl.dispatchEvent(new Event('input', { bubbles: true }));
    bodyEl.value = '修改后的正文';
    bodyEl.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true }));
    flushSync();

    // Immediately verify target draft shows n2 without waiting for slow n1 save, and n1 save was dispatched.
    expect(document.querySelector<HTMLInputElement>('input.ne-title')?.value).toBe('第二篇');
    expect(document.querySelector<HTMLTextAreaElement>('textarea.ne-ta')?.value).toBe('初始内容二');
    const n1Save = rpcCalls.find((c) => c.method === 'save' && c.params.file_name === 'n1.md');
    expect(n1Save?.params.body).toBe('修改后的正文');

    // Finish slow n1 save and verify n2 stays selected and clean.
    releaseSlowSave();
    await new Promise((r) => setTimeout(r, 15));
    flushSync();
    expect(document.querySelector<HTMLInputElement>('input.ne-title')?.value).toBe('第二篇');

    // Edit n2 and press Escape -> save runs before postHost({ cmd: 'close' }).
    const bodyEl2 = document.querySelector<HTMLTextAreaElement>('textarea.ne-ta')!;
    bodyEl2.value = '第二篇新内容';
    bodyEl2.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();

    // Test 2-step delete confirmation while still open (arms -> requires second click).
    const delBtn = document.querySelector<HTMLButtonElement>('button[title="永久删除文件"]')!;
    delBtn.click();
    flushSync();
    expect(delBtn.textContent).toContain('确认');
    expect(rpcCalls.some((c) => c.method === 'delete')).toBe(false);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    flushSync();
    expect(delBtn.textContent).not.toContain('确认');
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
    await new Promise((r) => setTimeout(r, 15));
    flushSync();
    expect(rpcCalls.some((c) => c.method === 'save' && c.params.file_name === 'n2.md' && c.params.body === '第二篇新内容')).toBe(true);
    expect(posted.some((m) => m.cmd === 'close')).toBe(true);

    window.tomoyo = undefined;
    unmount(app);
  });
});
