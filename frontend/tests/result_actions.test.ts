import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import TranslatorApp from '../src/apps/translator/TranslatorApp.svelte';
import { copyResult, openTranslation, saveResultNote } from '../src/lib/resultActions';
import { flowEffects } from '../src/lib/flowPreview';

type Msg = Record<string, unknown>;
const pending: Msg[] = [];
const listeners = new Set<(e: { data: unknown }) => void>();
let app: ReturnType<typeof mount> | undefined;

beforeEach(() => {
  document.body.innerHTML = '';
  pending.length = 0;
  window.chrome = { webview: {
    postMessage: (s) => { pending.push(JSON.parse(s)); },
    addEventListener: (_, cb) => { listeners.add(cb); },
    removeEventListener: (_, cb) => { listeners.delete(cb); },
  } };
});

afterEach(async () => {
  if (app) await unmount(app);
  app = undefined;
  listeners.clear();
  vi.unstubAllGlobals();
});

function reply(msg: Msg, status: string, revision?: number) {
  for (const f of [...listeners]) f({data: {event:'result_action_done',req_id:msg.req_id,status,revision}});
}

async function settle() {
  for (let n = 0; n < 5; n++) await Promise.resolve();
  flushSync();
}

async function setup() {
  let resolve!: (data: unknown) => void;
  const response = new Promise(r => resolve = r);
  window.tomoyo = {
    theme: 'light', initialQuery: 'sample',
    callPlugin: (async (method: string) => method === 'get_init'
      ? {text:'sample', engines:['preferred']} : response) as NonNullable<typeof window.tomoyo>['callPlugin'],
  } as NonNullable<typeof window.tomoyo>;
  app = mount(TranslatorApp, {target: document.body, props: {lang:'zh'}});
  await settle();
  const arm = [...document.querySelectorAll('button')].find(b => b.textContent?.includes('译完复制'));
  expect(arm).toBeTruthy();
  arm!.click();
  flushSync();
  reply(pending.find(m => m.cmd==='clipboard_guard')!, 'ready', 37);
  return async (success=true) => {
    resolve({data: {source_text:'sample',target_lang:'zh',results:[
      {engine_id:'other',engine_name:'Other',ok:success,translated:'another'},
      {engine_id:'preferred',engine_name:'Test',ok:success,translated:'new translation'},
    ]}});
    await settle();
  };
}

describe('verified workbench actions', () => {
  it('uses the preferred engine, waits for native confirmation, and respects intervening changes', async () => {
    const complete = await setup();
    await complete();
    const msg = pending.find(m=>m.cmd==='copy_text')!;
    expect(msg).toMatchObject({revision:37,text:'new translation'});
    expect(document.body.textContent).not.toContain('已复制译文');
    reply(msg,'changed');
    await settle();
    expect(document.body.textContent).toContain('剪贴板已更新');
    expect(document.body.textContent).toContain('new translation');
  });

  it('keeps source and retry when all engines fail',async () => {
    const complete=await setup();
    await complete(false);
    expect(pending.some(m=>m.cmd==='copy_text')).toBe(false);
    expect(document.querySelector('textarea')?.value).toBe('sample');
    expect(document.body.textContent).toContain('重试翻译');
  });

  it('invalidates pending results when the source is cleared via its context menu', async () => {
    const complete = await setup();
    document.querySelector('textarea')!.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true}));
    flushSync();
    const clear = [...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find(el => el.textContent?.includes('清空输入区'));
    expect(clear).toBeTruthy();
    clear!.click();
    await complete();
    expect(document.querySelector('textarea')!.value).toBe('');
    expect(pending.some(m => m.cmd==='copy_text')).toBe(false);
  });

  it('matches acknowledgements by request and handles failures without a false success', async () => {
    const copy = copyResult('body','原文',false);
    const note = saveResultNote('body',false);
    reply(pending[1]!, 'saved');
    reply(pending[0]!, 'failed');
    expect(await copy).toContain('未确认');
    expect(await note).toContain('已存到');
    expect(listeners.size).toBe(0);
    expect(await copyResult('body','译文',false,null)).toContain('手动复制');
    expect(pending).toHaveLength(2);
  });

  it('preserves JSON-shaped OCR and warns about effects without running a template', async () => {
    const text = '{"text":"nested","status":42}';
    const result = openTranslation(text,true);
    expect(JSON.parse(String(pending[0]!.query))).toEqual({text});
    reply(pending[0]!, 'opened');
    expect(await result).toContain('Sent');
    expect(flowEffects([{kind:'llm_transform'}, {kind:'paste_text'}],false)).toContain('粘贴回原窗口');
    expect(flowEffects([{kind:'capture_translate'}, {kind:'copy_text'}],false)).not.toContain('写入剪贴板');
  });
});
