<script module lang="ts">
  import type { SelectOption } from '../../lib/types';
  import { wbPick, type WorkbenchLang } from '../clipboard/workbenchUx';

  const KNOWN_CODES = ['auto', 'zh-Hans', 'en', 'ja', 'ko', 'fr', 'de'];

  export function buildSrcLangOptions(lang: WorkbenchLang): SelectOption[] {
    return [
      { value: 'auto', label: wbPick(lang, '自动检测', 'Auto detect') },
      { value: 'zh-Hans', label: wbPick(lang, '中文', 'Chinese') },
      { value: 'en', label: 'English' },
      { value: 'ja', label: '日本語' },
      { value: 'ko', label: '한국어' },
      { value: 'fr', label: 'Français' },
      { value: 'de', label: 'Deutsch' },
    ];
  }

  export function buildTgtLangOptions(lang: WorkbenchLang): SelectOption[] {
    return [
      { value: 'auto', label: wbPick(lang, '中 ⇄ 英 自动', 'ZH ⇄ EN Auto') },
      { value: 'zh-Hans', label: wbPick(lang, '简体中文', 'Simplified Chinese') },
      { value: 'en', label: 'English' },
      { value: 'ja', label: '日本語' },
      { value: 'ko', label: '한국어' },
      { value: 'fr', label: 'Français' },
      { value: 'de', label: 'Deutsch' },
    ];
  }

  export function buildStyleOptions(lang: WorkbenchLang): SelectOption[] {
    return [
      { value: 'standard', label: wbPick(lang, '标准', 'Standard') },
      { value: 'academic', label: wbPick(lang, '学术', 'Academic') },
      { value: 'code', label: wbPick(lang, '代码', 'Code') },
      { value: 'business', label: wbPick(lang, '商务', 'Business') },
      { value: 'polish', label: wbPick(lang, '润色', 'Polish') },
    ];
  }

  function normalizeLangCode(code?: string): string {
    if (!code) return '';
    if (code.startsWith('zh')) return 'zh-Hans';
    const hit = KNOWN_CODES.find((c) => c === code || c.split('-')[0] === code.split('-')[0]);
    return hit || '';
  }

  export function computeSwappedLangs(srcLang: string, tgtLang: string, detectedCode?: string): [string, string] {
    const det = normalizeLangCode(detectedCode);
    if (srcLang !== 'auto') {
      const effTgt = tgtLang === 'auto' ? (srcLang === 'zh-Hans' ? 'en' : 'zh-Hans') : tgtLang;
      return [effTgt, srcLang];
    }
    if (tgtLang === 'auto') {
      return ['auto', det === 'zh-Hans' ? 'en' : 'zh-Hans'];
    }
    if (det && det !== tgtLang) {
      return [tgtLang, det];
    }
    return [srcLang, tgtLang === 'zh-Hans' ? 'en' : 'zh-Hans'];
  }

  export function speakTranslatorText(text: string, langHint = '', uiLang: WorkbenchLang = 'zh'): string {
    const clean = text.trim();
    if (!clean || typeof window === 'undefined' || !('speechSynthesis' in window)) return '';
    try {
      window.speechSynthesis.cancel();
      const u = new SpeechSynthesisUtterance(clean.slice(0, 600));
      if (langHint === 'zh-Hans' || /[\u4e00-\u9fff]/.test(clean)) u.lang = 'zh-CN';
      else if (langHint === 'ja') u.lang = 'ja-JP';
      else if (langHint === 'ko') u.lang = 'ko-KR';
      else if (langHint === 'fr') u.lang = 'fr-FR';
      else if (langHint === 'de') u.lang = 'de-DE';
      else u.lang = 'en-US';
      window.speechSynthesis.speak(u);
      return wbPick(uiLang, '正在朗读…', 'Speaking…');
    } catch {
      return wbPick(uiLang, '朗读启动失败', 'Speech unavailable');
    }
  }
</script>

<script lang="ts">
  import {
    ArrowLeftRight, BookMarked, History, Pin, Settings, SlidersHorizontal, Sparkles, X,
  } from '@lucide/svelte';
  import Button from '../../lib/ui/Button.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import Switch from '../../lib/ui/Switch.svelte';

  interface Props {
    lang: WorkbenchLang;
    srcLang: string;
    tgtLang: string;
    style: string;
    autoTranslate: boolean;
    optionsOpen: boolean;
    loading: boolean;
    drawer: 'wordbook' | 'history' | null;
    pinnedTop: boolean;
    onChangeSrc: (v: string) => void;
    onChangeTgt: (v: string) => void;
    onChangeStyle: (v: string) => void;
    onSwap: () => void;
    onTranslate: () => void;
    onToggleOptions: () => void;
    onToggleDrawer: (mode: 'wordbook' | 'history') => void;
    onOpenSettings: () => void;
    onTogglePin: () => void;
    onClose: () => void;
  }

  let {
    lang,
    srcLang,
    tgtLang,
    style,
    autoTranslate = $bindable(),
    optionsOpen,
    loading,
    drawer,
    pinnedTop,
    onChangeSrc,
    onChangeTgt,
    onChangeStyle,
    onSwap,
    onTranslate,
    onToggleOptions,
    onToggleDrawer,
    onOpenSettings,
    onTogglePin,
    onClose,
  }: Props = $props();

  let srcOpts = $derived(buildSrcLangOptions(lang));
  let tgtOpts = $derived(buildTgtLangOptions(lang));
  let styleOpts = $derived(buildStyleOptions(lang));
  let hasCustomOpts = $derived(style !== 'standard' || !autoTranslate);
</script>

<header class="wb-head">
  <div class="lang-capsule">
    <Select value={srcLang} options={srcOpts} size="sm" minWidth="104px" onchange={onChangeSrc} />
    <Button variant="icon" size="sm" title={wbPick(lang, '互换语言', 'Swap languages')} onclick={onSwap}>
      <ArrowLeftRight size={14} />
    </Button>
    <Select value={tgtLang} options={tgtOpts} size="sm" minWidth="122px" onchange={onChangeTgt} />
    <Button variant="primary" size="sm" disabled={loading} onclick={onTranslate}>
      <Sparkles size={13} />
      {loading ? wbPick(lang, '翻译中…', 'Translating…') : wbPick(lang, '翻译', 'Translate')}
    </Button>
    <Button
      variant="ghost"
      size="sm"
      active={optionsOpen || hasCustomOpts}
      title={wbPick(lang, '语气风格与自动翻译选项', 'Tone style & auto-translate')}
      onclick={onToggleOptions}
    >
      <SlidersHorizontal size={13} />{wbPick(lang, '选项', 'Options')}
    </Button>
    {#if optionsOpen}
      <div class="opt-strip" data-tr-options>
        <Select value={style} options={styleOpts} size="sm" minWidth="78px" onchange={onChangeStyle} />
        <div class="auto-pill" title={wbPick(lang, '停顿后自动翻译', 'Auto-translate after pause')}>
          <span>{wbPick(lang, '自动', 'Auto')}</span>
          <Switch bind:checked={autoTranslate} />
        </div>
      </div>
    {/if}
  </div>

  <div class="hdr-tools">
    <Button variant="ghost" size="sm" active={drawer === 'wordbook'} onclick={() => onToggleDrawer('wordbook')}>
      <BookMarked size={14} />{wbPick(lang, '生词本', 'Wordbook')}
    </Button>
    <Button variant="ghost" size="sm" active={drawer === 'history'} onclick={() => onToggleDrawer('history')}>
      <History size={14} />{wbPick(lang, '历史', 'History')}
    </Button>
    <Button variant="icon" size="sm" title={wbPick(lang, '翻译插件设置', 'Translator settings')} onclick={onOpenSettings}>
      <Settings size={14} />
    </Button>
    <Button variant="icon" size="sm" active={pinnedTop} title={wbPick(lang, '窗口置顶 (Ctrl+Shift+T)', 'Pin on top (Ctrl+Shift+T)')} onclick={onTogglePin}>
      <Pin size={14} />
    </Button>
    <Button variant="icon" size="sm" title={wbPick(lang, '关闭 (Esc)', 'Close (Esc)')} onclick={onClose}>
      <X size={14} />
    </Button>
  </div>
</header>

<style>
  .lang-capsule, .hdr-tools, .opt-strip { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .opt-strip {
    padding-left: 6px;
    border-left: 1px solid var(--border);
  }
  .auto-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
