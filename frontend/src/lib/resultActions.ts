import { postHost, subscribeHost } from './ipc';

type Reply = { status: string; revision?: number };
let serial = 0;

// Match responses even when an OCR copy and an asynchronous note save overlap.
function request(start: (reqId: string) => void): Promise<Reply> {
  const reqId = 'workbench-' + (++serial);
  return new Promise((resolve) => {
    const finish = (reply: Reply) => {
      clearTimeout(timer);
      unsubscribe();
      resolve(reply);
    };
    const unsubscribe = subscribeHost((data) => {
      if (data.event === 'result_action_done' && data.req_id === reqId) {
        finish({ status: String(data.status), revision: Number(data.revision) });
      }
    });
    const timer = setTimeout(() => finish({ status: 'timeout' }), 8000);
    start(reqId);
  });
}

export async function clipboardGuard(): Promise<number | null> {
  const { status, revision } = await request((req_id) => postHost({ cmd: 'clipboard_guard', req_id }));
  return status === 'ready' && revision && Number.isInteger(revision) ? revision : null;
}

export async function copyResult(text: string, label: string, english: boolean, revision?: number | null) {
  if (revision === null) return english ? 'Translation ready. Use Copy to confirm.' : '译文已就绪，请手动复制';
  const { status } = await request((req_id) => postHost({ cmd: 'copy_text', req_id, text, revision }));
  if (status === 'copied') return english ? '✓ Copied ' + label : '✓ 已复制' + label;
  if (status === 'changed') return english ? 'Clipboard changed. Use Copy to replace it.' : '剪贴板已更新，译文仍在，可手动复制';
  return english ? 'Copy not confirmed. Try again.' : '未确认复制成功，请重试';
}

export async function saveResultNote(text: string, english: boolean) {
  const { status } = await request((req_id) => postHost({ cmd: 'save_result_note', req_id, text }));
  if (status === 'saved') return english ? '✓ Saved to Notes' : '✓ 已存到备忘录';
  if (status === 'timeout') return english ? 'Check Notes before retrying' : '未收到确认，请先查看备忘录';
  return english ? 'Save failed. Check Notes or copy the text.' : '未能保存，请检查备忘录插件或复制文本';
}

export async function openTranslation(text: string, english: boolean) {
  const query = text.trimStart().startsWith('{') ? JSON.stringify({ text }) : text;
  const { status } = await request((req_id) => postHost({ cmd: 'open_plugin_ui', plugin_id: 'dev.tomoyo.translate', query, req_id }));
  if (status === 'opened') return english ? 'Sent to Translator' : '已发送到翻译工作台';
  return english ? 'Unable to open Translator. Text kept.' : '未能打开翻译，原文已保留';
}
