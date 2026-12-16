import { describe, expect, it, beforeEach } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import MergeApp from '../src/apps/merge/MergeApp.svelte';

describe('Merge Studio WebView UI', () => {
  beforeEach(() => {
    document.body.innerHTML = '<div id="app"></div>';
    document.body.className = '';
  });

  it('hydrates initial image list, renders live preview, and executes merge RPCs', async () => {
    const calls: Array<{ method: string; params: Record<string, unknown> }> = [];
    window.tomoyo = {
      theme: 'light',
      initialQuery: JSON.stringify({ paths: ['a.png', 'b.jpg'], layout: 'vertical' }),
      callPlugin: async (method, params) => {
        const p = (params ?? {}) as Record<string, unknown>;
        calls.push({ method, params: p });
        if (method === 'inspect_images') {
          return {
            ok: true,
            items: [
              { path: 'a.png', name: 'a.png', width: 1080, height: 1920, bytes: 120000, mtime_secs: 100, thumb_data_url: '' },
              { path: 'b.jpg', name: 'b.jpg', width: 1080, height: 1920, bytes: 98000, mtime_secs: 200, thumb_data_url: '' },
            ],
          } as never;
        }
        if (method === 'render_preview') {
          return { ok: true, width: 1080, height: 1920, full_width: 1104, full_height: 3872, count: 2, preview_data_url: 'data:image/png;base64,AA==' } as never;
        }
        return { ok: true, width: 1104, height: 3872, bytes: 204800, copied: true, count: 2 } as never;
      },
      onEnter: () => {},
    };

    const app = mount(MergeApp, { target: document.getElementById('app')! });
    flushSync();
    await new Promise((r) => setTimeout(r, 40));
    flushSync();

    expect(document.body.textContent).toContain('图片列表 (2)');
    expect(document.body.textContent).toContain('1104×3872 px');
    expect(calls.some((c) => c.method === 'inspect_images')).toBe(true);
    expect(calls.some((c) => c.method === 'render_preview')).toBe(true);

    const exportBtn = [...document.querySelectorAll('button')].find((b) => b.textContent?.includes('复制并保存'));
    exportBtn?.click();
    await new Promise((r) => setTimeout(r, 20));
    flushSync();

    expect(calls.some((c) => c.method === 'execute_merge' && c.params.copy === true && c.params.save === true)).toBe(true);
    expect(document.querySelectorAll('select').length).toBe(0);

    // Selecting transparent background and then switching to JPG disables transparent & falls back to #FFFFFF.
    const transBtn = [...document.querySelectorAll<HTMLButtonElement>('button.mchip')].find((b) => b.textContent?.includes('透明'))!;
    transBtn.click();
    await new Promise((r) => setTimeout(r, 15));
    flushSync();
    const jpgBtn = [...document.querySelectorAll<HTMLButtonElement>('button.mchip')].find((b) => b.textContent?.includes('JPG 轻量'))!;
    jpgBtn.click();
    await new Promise((r) => setTimeout(r, 150));
    flushSync();
    expect(transBtn.disabled).toBe(true);
    expect(calls.some((c) => c.method === 'render_preview' && c.params.format === 'jpg' && c.params.bg === '#FFFFFF')).toBe(true);

    unmount(app);
  });
});
