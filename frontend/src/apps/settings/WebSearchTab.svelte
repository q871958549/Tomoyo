<script lang="ts">
  import Icon from '../../lib/ui/Icon.svelte';
  import { tr, type Lang } from '../../lib/i18n';
  import type { TomoyoConfig, WebSearchEngine } from '../../lib/types';
  import Select from '../../lib/ui/Select.svelte';

  let { cfg, lang, onSave }: { cfg: TomoyoConfig; lang: Lang; onSave: (delayMs?: number) => void } = $props();

  const RESERVED = new Set('f,ev,cb,tr,fy,cap,shot,jt,pin,jtocr,jtfy,w,kill,ps,snip,=,b64,b64d'.split(','));
  const PRESET_LIST = `bing|Bing Search|https://www.bing.com/search?q={q}
wiki|Wikipedia|https://en.wikipedia.org/wiki/Special:Search?search={q}
bili|Bilibili|https://search.bilibili.com/all?keyword={q}
npm|npm|https://www.npmjs.com/search?q={q}
pypi|PyPI|https://pypi.org/search/?q={q}
so|StackOverflow|https://stackoverflow.com/search?q={q}
custom|Custom|https://example.com/search?q={q}`.split('\n').map((s) => s.split('|'));
  const PRESETS: Record<string, WebSearchEngine> = Object.fromEntries(PRESET_LIST.map(([k, name, url]) => [k, { keyword: k === 'custom' ? 'my' : k, name, url }]));
  const presetOptions = PRESET_LIST.map(([value, name]) => ({ value, label: value === 'custom' ? '自定义空白项…' : `${name} (${value})` }));

  const isValidKw = (kw: string) => { const k = kw.trim().toLowerCase(); return /^[a-z0-9_-]{1,16}$/.test(k) && !RESERVED.has(k); };
  const isValidUrl = (url: string) => { const u = url.trim(); return /^https?:\/\/[^\s]{4,500}$/i.test(u) && u.includes('{q}'); };
  let hasInvalid = $derived(cfg.web_searches.some((w) => !isValidKw(w.keyword) || !w.name.trim() || !isValidUrl(w.url)));

  function addPreset(key: string) {
    const p = PRESETS[key];
    if (!p || cfg.web_searches.length >= 24 || (key !== 'custom' && cfg.web_searches.some((w) => w.keyword === p.keyword))) return;
    cfg.web_searches = [...cfg.web_searches, { ...p }];
    if (!hasInvalid) onSave(0);
  }
  const onEdit = () => { if (!hasInvalid) onSave(320); };
</script>

<div class="tab-head"><h2>{tr(lang, 'h_web')}</h2><p class="tab-lead">{tr(lang, 'lead_web')}</p></div>

<div class="t-card web-card">
  <div class="web-bar">
    <span class="t-desc">{tr(lang, 'web_preset_hint')}</span>
    <Select value="" options={presetOptions} placeholder={tr(lang, 'web_preset_opt')} align="right" minWidth="172px" onchange={addPreset} />
  </div>
  <div class="web-grid web-head"><span>{tr(lang, 'th_kw')}</span><span>{tr(lang, 'th_name')}</span><span>{tr(lang, 'th_url')}</span><span></span></div>
  <div class="web-rows">
    {#each cfg.web_searches as row, idx}
      <div class="web-grid web-row">
        <input class="s-inp {!isValidKw(row.keyword) ? 'is-inv' : ''}" maxlength="16" bind:value={row.keyword} oninput={onEdit} />
        <input class="s-inp {!row.name.trim() ? 'is-inv' : ''}" maxlength="48" bind:value={row.name} oninput={onEdit} style="font-family:inherit" />
        <input class="s-inp {!isValidUrl(row.url) ? 'is-inv' : ''}" type="url" maxlength="300" bind:value={row.url} oninput={onEdit} />
        <button class="t-btn t-btn-danger t-btn-sm" onclick={() => { cfg.web_searches = cfg.web_searches.filter((_, i) => i !== idx); if (!hasInvalid) onSave(0); }}><Icon name="Trash2" />{tr(lang, 'del')}</button>
      </div>
    {/each}
  </div>
  {#if hasInvalid}
    <div class="web-err">{lang === 'en' ? 'Fix invalid rows (keyword: 1–16 a-z0-9_- not conflicting with built-ins; URL: http(s):// with {q}).' : '存在格式错误的行（关键词 1–16 位英文数字且不可与内置前缀冲突；URL 需为 http(s):// 且含 {q}）。'}</div>
  {/if}
</div>
