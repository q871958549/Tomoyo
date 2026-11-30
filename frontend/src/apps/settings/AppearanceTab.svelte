<script lang="ts">
  import { tr, type Lang } from '../../lib/i18n';
  import { formatFontStack } from '../../lib/ipc';
  import type { TomoyoConfig, TypographyConfig } from '../../lib/types';
  import Button from '../../lib/ui/Button.svelte';
  import Segmented from '../../lib/ui/Segmented.svelte';
  import Select from '../../lib/ui/Select.svelte';
  import Slider from '../../lib/ui/Slider.svelte';

  interface Props {
    cfg: TomoyoConfig;
    lang: Lang;
    systemFonts?: string[];
    onThemePick: (name: string) => void;
    onSave: (delayMs?: number) => void;
  }

  let { cfg = $bindable(), lang, systemFonts = [], onThemePick, onSave }: Props = $props();
  const t = (zh: string, en: string) => (lang === 'en' ? en : zh);

  const themes = [
    { id: 'light', nameKey: 'thm_light', descKey: 'thm_light_d', bg: '#F4F5F8', card: '#FFF', txt: '#1E293B', bar: '#4F6AF5' },
    { id: 'dark', nameKey: 'thm_dark', descKey: 'thm_dark_d', bg: '#16161B', card: '#22222A', txt: '#E2E8F0', bar: '#3B82F6' },
    { id: 'midnight', nameKey: 'thm_mid', descKey: 'thm_mid_d', bg: '#0E111B', card: '#171C2D', txt: '#DCE2F2', bar: '#6366F1' },
  ];

  const DEF: TypographyConfig = { font_family: '', title_weight: 500, subtitle_weight: 400, title_size: 16 };
  const FONT_PRESETS = $derived([
    { id: 'native', label: t('系统原生', 'Native OS'), family: '', legacy: '' },
    { id: 'modern', label: t('极简现代 · 思源黑体 / 鸿蒙', 'Modern · Noto SC / Harmony'), family: 'Geist, HarmonyOS Sans SC, Noto Sans SC, Noto Sans CJK SC, PingFang SC, 等线, DengXian', legacy: 'Geist, HarmonyOS Sans SC' },
    { id: 'geek', label: t('极客清晰 · Cascadia / 更纱', 'Geek · Cascadia / Sarasa'), family: 'IBM Plex Sans, Sarasa UI SC, Maple Mono NF CN, Cascadia Code, Consolas', legacy: 'IBM Plex Sans, Sarasa UI SC' },
    { id: 'tech', label: t('干练轻盈 · 等线 / 正黑', 'Clean · DengXian / Jakarta'), family: 'Plus Jakarta Sans, MiSans, 等线, DengXian, Microsoft JhengHei UI, Bahnschrift', legacy: 'Plus Jakarta Sans, MiSans' },
    { id: 'wenkai', label: t('温润书卷 · 文楷 / 楷体', 'Kai · WenKai / KaiTi'), family: 'LXGW WenKai Screen, LXGW WenKai, 楷体, KaiTi, 仿宋, FangSong, Noto Serif CJK SC', legacy: 'LXGW WenKai Screen' },
  ]);
  let typo = $derived<TypographyConfig>({ ...DEF, ...(cfg.typography || {}) });
  let previewFont = $derived(typo.font_family ? formatFontStack(typo.font_family) : 'var(--font-ui)');
  const isCjkFace = (f: string) => /[^\x00-\x7F]|sc|tc|cjk|wenkai|harmony|sarasa|misans|pingfang|yahei|jhenghei|dengxian|kaiti|fangsong|sim/i.test(f);
  function resolveLiveFace(stack: string): string {
    if (!stack.trim()) return '';
    const hits = stack.split(',').map((s) => s.trim()).filter(Boolean)
      .map((c) => systemFonts.find((f) => f.toLowerCase() === c.toLowerCase())).filter(Boolean) as string[];
    return hits.find(isCjkFace) ?? hits[0] ?? '';
  }
  let resolvedFace = $derived(resolveLiveFace(typo.font_family));
  let activePreset = $derived(FONT_PRESETS.find((p) => p.family === typo.font_family || (!!p.legacy && p.legacy === typo.font_family)));
  let fontOpts = $derived([
    { value: '', label: t('跟随系统原生 UI 字体（推荐）', 'System Native UI Stack (Recommended)') },
    ...(activePreset && activePreset.family ? [{ value: typo.font_family, label: activePreset.label }] : []),
    ...systemFonts.filter((f) => f !== typo.font_family).map((f) => ({ value: f, label: f })),
  ]);

  function setTypo(patch: Partial<TypographyConfig>) {
    cfg.typography = { ...typo, ...patch };
    onSave(0);
  }

  const wOpts = $derived([
    { value: '300', label: t('细 300', 'Light') },
    { value: '400', label: t('常规 400', 'Regular') },
    { value: '500', label: t('中等 500', 'Medium') },
    { value: '600', label: t('半粗 600', 'Semi') },
    { value: '700', label: t('粗体 700', 'Bold') },
  ]);
  const sOpts = [14, 15, 16, 17, 18].map((n) => ({ value: String(n), label: `${n}px` }));
  const posText = $derived(t(`已记忆位置 (${cfg.window.custom_x}, ${cfg.window.custom_y})`, `Saved (${cfg.window.custom_x}, ${cfg.window.custom_y})`));
</script>

<div class="tab-head">
  <h2>{tr(lang, 'h_appearance')}</h2>
  <p class="tab-lead">{tr(lang, 'lead_appearance')}</p>
</div>

<div class="t-card">
  <div class="t-row col-row">
    <div class="t-label">{tr(lang, 'lbl_theme')}</div>
    <div class="thm-grid">
      {#each themes as th}
        <button type="button" class="thm-card {cfg.theme === th.id ? 'is-on' : ''}" onclick={() => onThemePick(th.id)}>
          <div class="thm-sw" style:background={th.bg}>
            <div class="sw-b" style:background={th.bar}></div>
            <div class="sw-r" style:background={th.card}><span style:background={th.txt}></span></div>
            <div class="sw-r" style:background={th.card} style:opacity=".65"><span style:background={th.txt}></span></div>
          </div>
          <div class="t-label">{tr(lang, th.nameKey)}</div>
          <div class="t-desc">{tr(lang, th.descKey)}</div>
        </button>
      {/each}
    </div>
  </div>
</div>

<div class="t-card" style="margin-top:14px">
  <div class="t-row">
    <div>
      <div class="t-label">{t('搜索结果字体与现代排版', 'Result Typography')}</div>
      <div class="t-desc">{t('自定义字体、字重与字号，保存即刻生效', 'Font family, weights & size (live)')}</div>
    </div>
    <Button size="sm" variant="secondary" onclick={() => setTypo(DEF)}>{t('恢复默认', 'Reset')}</Button>
  </div>

  <div class="t-row col-row">
    <div class="tp-box" style:font-family={previewFont}>
      <div class="tp-r is-on">
        <span class="tp-i">T</span>
        <div class="tp-m">
          <div style:font-weight={typo.title_weight} style:font-size="{typo.title_size}px"><mark>Tomoyo</mark> {t('启动器 · 排版预览', 'Launcher · Typography')}</div>
          <div class="tp-s" style:font-weight={typo.subtitle_weight} style:font-size="{Math.max(11, typo.title_size - 3)}px">{t('系统应用 · 原生次像素渲染', 'App · Native Subpixel')}</div>
        </div>
        <span class="t-kbd">Enter</span>
      </div>
      <div class="tp-r">
        <span class="tp-i" style:background="#dc2626">PDF</span>
        <div class="tp-m">
          <div style:font-weight={typo.title_weight} style:font-size="{typo.title_size}px">{t('2026 体验方案.pdf', 'Architecture.pdf')}</div>
          <div class="tp-s" style:font-weight={typo.subtitle_weight} style:font-size="{Math.max(11, typo.title_size - 3)}px">D:\Docs · 2.4 MB</div>
        </div>
        <span class="t-kbd">Alt+2</span>
      </div>
    </div>
  </div>

  <div class="t-row col-row">
    <div>
      <div class="t-label">{t('一键字体方案', 'Quick Font Presets')}</div>
      <div class="t-desc">
        {#if !typo.font_family}
          {t('点击即时预览并同步应用至设置中心与主启动器（当前：系统原生）', 'Applies live to Settings & Launcher (Active: Native OS)')}
        {:else if resolvedFace}
          {t(`当前本机命中渲染字体：${resolvedFace}`, `Resolved OS font: ${resolvedFace}`)}
        {:else if systemFonts.length > 0}
          {t('当前方案字体未安装，已自动回退系统默认字体', 'Preset font not installed; fell back to OS default')}
        {:else}
          {t('西文与中文混排栈，点击即时预览并应用到搜索框与列表', 'Curated Latin + CJK stack applied live')}
        {/if}
      </div>
    </div>
    <div class="chip-grid">
      {#each FONT_PRESETS as p}
        <button
          type="button"
          class="t-chip {typo.font_family === p.family || (!!p.legacy && typo.font_family === p.legacy) ? 'is-on' : ''}"
          onclick={() => setTypo({ font_family: p.family })}
        >{p.label}</button>
      {/each}
    </div>
  </div>
  <div class="t-row">
    <div>
      <div class="t-label">{t('字体选择', 'Font Family')}</div>
      <div class="t-desc">{t('默认跟随系统原生 UI 字体，可搜索本机已装字体', 'Native OS UI stack by default, or search installed fonts')}</div>
    </div>
    <Select value={typo.font_family} options={fontOpts} searchable={true} align="right" minWidth="248px" onchange={(v) => setTypo({ font_family: v })} />
  </div>
  <div class="t-row"><div class="t-label">{t('标题粗细', 'Title Weight')}</div><Segmented options={wOpts} value={String(typo.title_weight)} onchange={(v) => setTypo({ title_weight: Number(v) })} /></div>
  <div class="t-row"><div class="t-label">{t('副标题粗细', 'Subtitle Weight')}</div><Segmented options={wOpts.slice(0, 4)} value={String(typo.subtitle_weight)} onchange={(v) => setTypo({ subtitle_weight: Number(v) })} /></div>
  <div class="t-row"><div class="t-label">{t('标题字号', 'Title Size')}</div><Segmented options={sOpts} value={String(typo.title_size)} onchange={(v) => setTypo({ title_size: Number(v) })} /></div>
</div>

<div class="t-card" style="margin-top:14px">
  <div class="t-row">
    <div><div class="t-label">{tr(lang, 'lbl_width')}</div><div class="t-desc">{tr(lang, 'desc_width')}</div></div>
    <Slider value={cfg.window.width_dip} min={520} max={1600} step={20} format={(v) => `${v} px`} oninput={(v) => { cfg.window.width_dip = v; onSave(120); }} />
  </div>
  <div class="t-row">
    <div><div class="t-label">{tr(lang, 'lbl_rows')}</div><div class="t-desc">{tr(lang, 'desc_rows')}</div></div>
    <Slider value={cfg.window.max_visible_rows} min={4} max={18} step={1} format={(v) => (lang === 'en' ? `${v}` : `${v} 行`)} oninput={(v) => { cfg.window.max_visible_rows = v; cfg.window.custom_height_dip = null; onSave(120); }} />
  </div>
  <div class="t-row">
    <div><div class="t-label">{tr(lang, 'lbl_preview_w')}</div><div class="t-desc">{tr(lang, 'desc_preview_w')}</div></div>
    <Slider value={cfg.window.preview_width_dip} min={220} max={620} step={10} format={(v) => `${v} px`} oninput={(v) => { cfg.window.preview_width_dip = v; onSave(120); }} />
  </div>
  <div class="t-row">
    <div><div class="t-label">{tr(lang, 'lbl_pos')}</div><div class="t-desc">{cfg.window.custom_x !== null ? posText : tr(lang, 'pos_auto')}</div></div>
    <Button size="sm" disabled={cfg.window.custom_x === null && (cfg.window.custom_height_dip ?? null) === null} onclick={() => { cfg.window.custom_x = null; cfg.window.custom_y = null; cfg.window.custom_height_dip = null; onSave(0); }}>{tr(lang, 'btn_reset_pos')}</Button>
  </div>
</div>

<style>
  .thm-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
  .thm-card { text-align: left; padding: 10px; border-radius: 10px; border: 1.5px solid var(--border); background: var(--canvas); cursor: pointer; }
  .thm-card.is-on { border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-soft); }
  .thm-sw { height: 64px; border-radius: 7px; padding: 7px; display: flex; flex-direction: column; gap: 5px; margin-bottom: 7px; border: 1px solid rgba(128,128,128,.2); }
  .sw-b { height: 6px; width: 42%; border-radius: 3px; }
  .sw-r { height: 14px; border-radius: 4px; display: flex; align-items: center; padding: 0 6px; }
  .sw-r span { height: 4px; width: 65%; border-radius: 2px; opacity: .75; }
  .tp-box { border-radius: 9px; padding: 6px; display: flex; flex-direction: column; gap: 4px; background: var(--canvas); border: 1px solid var(--border); }
  .tp-r { display: flex; align-items: center; gap: 9px; padding: 6px 8px; border-radius: 7px; border: 1px solid transparent; }
  .tp-r.is-on { background: var(--accent-soft); border-color: var(--accent); }
  .tp-i { width: 26px; height: 26px; border-radius: 6px; background: var(--accent); color: #fff; font-weight: 600; font-size: 9.5px; display: grid; place-items: center; flex-shrink: 0; }
  .tp-m { flex: 1; min-width: 0; line-height: 1.3; white-space: nowrap; overflow: hidden; }
  .tp-m div { overflow: hidden; text-overflow: ellipsis; }
  .tp-m mark { background: none; color: var(--accent); }
  .tp-s { color: var(--muted); }
</style>
